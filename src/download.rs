use crate::{
    drive::Drive,
    language::Language,
    library::{Location, Track, TrackRef},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use tempfile::{Builder, NamedTempFile};
use tokio::{io::AsyncWriteExt, runtime::Handle, sync::mpsc};

#[derive(Deserialize, Serialize)]
pub struct DownloadedFile {
    path: PathBuf,
    bytes: u64,
}

impl DownloadedFile {
    pub fn exists_in(&self, directory: &Path) -> bool {
        self.path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
            && directory
                .join(&self.path)
                .metadata()
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() == self.bytes)
    }
}

pub struct Request {
    pub base: PathBuf,
    pub tracks: Vec<TrackRef>,
    pub drive: Option<Arc<Drive>>,
    pub language: Language,
}

pub enum Event {
    Track {
        base: PathBuf,
        key: String,
        result: Result<DownloadedFile>,
    },
    Batch {
        completed: usize,
        failed: usize,
        error: Option<String>,
    },
}

pub fn start(
    runtime: &Handle,
    report: impl Fn(Event) + Send + 'static,
) -> mpsc::UnboundedSender<Request> {
    let (send, mut requests) = mpsc::unbounded_channel::<Request>();
    runtime.spawn(async move {
        while let Some(request) = requests.recv().await {
            let mut completed = 0;
            let mut failed = 0;
            let mut error = None;
            for track in request.tracks {
                let result = save_track(
                    &request.base,
                    &track,
                    request.drive.as_deref(),
                    request.language,
                )
                .await;
                match &result {
                    Ok(_) => completed += 1,
                    Err(problem) => {
                        failed += 1;
                        if error.is_none() {
                            error = Some(format!("{} · {problem:#}", track.title()));
                        }
                    }
                }
                report(Event::Track {
                    base: request.base.clone(),
                    key: track.key(),
                    result,
                });
            }
            report(Event::Batch {
                completed,
                failed,
                error,
            });
        }
    });
    send
}

pub fn default_directory() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr::null_mut};
        use windows_sys::Win32::{
            System::Com::CoTaskMemFree,
            UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath},
        };
        // SAFETY: Copy the shell buffer before releasing it with CoTaskMemFree.
        unsafe {
            let mut path = null_mut();
            let result = SHGetKnownFolderPath(&FOLDERID_Downloads, 0, null_mut(), &mut path);
            if result >= 0 && !path.is_null() {
                let length = (0..).take_while(|&index| *path.add(index) != 0).count();
                let value = OsString::from_wide(std::slice::from_raw_parts(path, length));
                CoTaskMemFree(path.cast());
                return Some(PathBuf::from(value).join("MixArsivi"));
            }
            if !path.is_null() {
                CoTaskMemFree(path.cast());
            }
        }
    }
    std::env::home_dir().map(|home| home.join("Downloads").join("MixArsivi"))
}

async fn save_track(
    base: &Path,
    track: &Track,
    drive: Option<&Drive>,
    lang: Language,
) -> Result<DownloadedFile> {
    ensure!(
        track.can_download,
        "{}",
        lang.text(
            "Drive bu dosyanın indirilmesine izin vermiyor.",
            "Drive does not allow downloads for this file."
        )
    );
    let root = base.to_owned();
    let folders = track.download_folders.clone();
    let name = track
        .name
        .rsplit_once('.')
        .map_or(track.name.as_str(), |(stem, _)| stem);
    let stem = safe_component(name);
    let extension = track.format().to_owned();
    let (mut temp, relative, already_local) = tokio::task::spawn_blocking({
        let local = match &track.location {
            Location::Local(path) => Some(path.clone()),
            Location::Drive { .. } => None,
        };
        move || prepare(&root, &folders, &stem, &extension, local.as_deref(), lang)
    })
    .await??;
    if let Some(bytes) = already_local {
        return Ok(DownloadedFile {
            path: relative,
            bytes,
        });
    }
    let temp = temp.take().context("download temporary file")?;
    let mut output = tokio::fs::File::from_std(temp.reopen()?);
    let bytes = match &track.location {
        Location::Local(path) => {
            let mut input = tokio::fs::File::open(path).await?;
            tokio::io::copy(&mut input, &mut output).await?
        }
        Location::Drive { id, size } => {
            let drive = drive
                .context(lang.text("Önce Google ile giriş yap.", "Sign in with Google first."))?;
            let bytes = drive.download(id, &mut output, lang).await?;
            ensure!(
                bytes == *size,
                "{}",
                lang.text("Dosya boyutu değişti veya aktarım yarıda kesildi. Klasörü yenileyip tekrar dene.",
                          "The file size changed or the transfer ended early. Refresh the folder and try again.")
            );
            bytes
        }
    };
    output.flush().await?;
    output.sync_all().await?;
    drop(output);
    let target_parent = temp
        .path()
        .parent()
        .context("download temporary directory")?
        .to_owned();
    let path = tokio::task::spawn_blocking(move || commit(temp, &target_parent, &relative, bytes))
        .await??;
    Ok(path)
}

fn prepare(
    base: &Path,
    folders: &[String],
    stem: &str,
    extension: &str,
    local: Option<&Path>,
    lang: Language,
) -> Result<(Option<NamedTempFile>, PathBuf, Option<u64>)> {
    fs::create_dir_all(base)?;
    let canonical_base = fs::canonicalize(base)?;
    let mut directory = canonical_base.clone();
    for name in folders {
        directory.push(safe_component(name));
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        directory = fs::canonicalize(directory)?;
        ensure!(
            directory.starts_with(&canonical_base),
            "{}",
            lang.text(
                "İndirme alt klasörü seçilen konumun dışına çıkıyor.",
                "The download subfolder points outside the selected location.",
            )
        );
    }
    let name = format!("{stem}.{extension}");
    let desired = directory.join(&name);
    let relative = desired.strip_prefix(&canonical_base)?.to_owned();
    if let Some(path) = local
        && let Ok(path) = fs::canonicalize(path)
        && fs::canonicalize(&desired).is_ok_and(|desired| desired == path)
    {
        return Ok((None, relative, Some(path.metadata()?.len())));
    }
    let temp = Builder::new()
        .prefix(".mix-")
        .suffix(".part")
        .tempfile_in(&directory)?;
    Ok((Some(temp), relative, None))
}

fn commit(
    temp: NamedTempFile,
    directory: &Path,
    relative: &Path,
    bytes: u64,
) -> Result<DownloadedFile> {
    let path = persist_unique(temp, directory, relative)?;
    Ok(DownloadedFile { path, bytes })
}

pub(crate) fn persist_unique(
    mut temp: NamedTempFile,
    directory: &Path,
    relative: &Path,
) -> Result<PathBuf> {
    let original = relative.file_name().context("download file name")?;
    let stem = relative
        .file_stem()
        .and_then(|value| value.to_str())
        .context("download file stem")?;
    let extension = relative
        .extension()
        .and_then(|value| value.to_str())
        .context("download extension")?;
    for index in 1_u64.. {
        let name = if index == 1 {
            original.to_owned()
        } else {
            format!("{stem} ({index}).{extension}").into()
        };
        match temp.persist_noclobber(directory.join(&name)) {
            Ok(_) => return Ok(relative.with_file_name(name)),
            Err(error) if error.error.kind() == ErrorKind::AlreadyExists => temp = error.file,
            Err(error) => return Err(error.into()),
        }
    }
    unreachable!()
}

pub(crate) fn safe_component(value: &str) -> String {
    let mut name: String = value
        .chars()
        .take(75)
        .map(|letter| {
            if letter.is_control() || "<>:\"/\\|?*".contains(letter) {
                '_'
            } else {
                letter
            }
        })
        .collect();
    name = name.trim_matches([' ', '.']).to_owned();
    let first = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let is_port = first
        .strip_prefix("COM")
        .or_else(|| first.strip_prefix("LPT"))
        .is_some_and(|number| {
            ["1", "2", "3", "4", "5", "6", "7", "8", "9", "¹", "²", "³"].contains(&number)
        });
    if name.is_empty() {
        name = "_".into();
    }
    if is_port
        || matches!(
            first.as_str(),
            "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
        )
    {
        name.insert(0, '_');
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_names_and_local_downloads_preserve_existing_files() {
        assert_eq!(safe_component("LPT²"), "_LPT²");
        assert_eq!(safe_component(".."), "_");
        assert_eq!(safe_component("A/B:C"), "A_B_C");
        let workspace = tempfile::tempdir().unwrap();
        let source = workspace.path().join("my-track.mp3");
        fs::write(&source, b"copied audio").unwrap();
        let base = workspace.path().join("output");
        let folder = base.join("Mix").join("Live");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("my-track.mp3"), b"existing audio").unwrap();

        let track = Track {
            name: "my-track.mp3".into(),
            folder: "Live".into(),
            source: Arc::new(crate::library::Folder::Local(workspace.path().to_owned())),
            parent: Arc::new(crate::library::Folder::Local(workspace.path().to_owned())),
            download_folders: Arc::from(["Mix".into(), "Live".into()]),
            location: Location::Local(source),
            can_download: true,
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let downloaded = runtime
            .block_on(save_track(&base, &track, None, Language::En))
            .unwrap();
        assert!(downloaded.exists_in(&base));
        assert_eq!(
            fs::read(folder.join("my-track.mp3")).unwrap(),
            b"existing audio"
        );
        assert_eq!(
            fs::read(folder.join("my-track (2).mp3")).unwrap(),
            b"copied audio"
        );
        fs::remove_file(folder.join("my-track (2).mp3")).unwrap();
        assert!(!downloaded.exists_in(&base));
    }
}
