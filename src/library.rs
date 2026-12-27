use crate::{download::DownloadedFile, language::Language};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
};
use walkdir::WalkDir;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    Local(PathBuf),
    Drive { id: String, size: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub name: String,
    pub folder: Arc<str>,
    pub source: Arc<Folder>,
    pub parent: Arc<Folder>,
    pub download_folders: Arc<[String]>,
    pub can_download: bool,
    pub location: Location,
}

impl Track {
    pub fn key(&self) -> String {
        match &self.location {
            Location::Local(path) => format!("local:{}", path.to_string_lossy()),
            Location::Drive { id, .. } => format!("drive:{id}"),
        }
    }

    pub fn format(&self) -> &str {
        audio_extension(Path::new(&self.name)).unwrap_or("mp3")
    }

    pub fn title(&self) -> &str {
        Path::new(&self.name)
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or(&self.name)
    }
}

pub const AUDIO_FORMATS: [&str; 6] = ["mp3", "m4a", "flac", "wav", "ogg", "aac"];

pub fn audio_extension(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?;
    AUDIO_FORMATS
        .into_iter()
        .find(|format| ext.eq_ignore_ascii_case(format))
}

pub fn search_key(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter_map(|letter| match letter {
            '\u{0307}' => None,
            'ı' => Some('i'),
            _ => Some(letter),
        })
        .collect()
}

pub type TrackRef = Arc<Track>;

pub fn sort_tracks(tracks: &mut [TrackRef]) {
    let mut folders = HashMap::new();
    for track in &*tracks {
        folders
            .entry(track.folder.clone())
            .or_insert_with(|| search_key(&track.folder));
    }
    tracks.sort_by_cached_key(|track| (search_key(&track.name), folders[&track.folder].as_str()));
}

pub fn move_item<T>(items: &mut [T], from: usize, to: usize) {
    if from < to {
        items[from..=to].rotate_left(1);
    } else {
        items[to..=from].rotate_right(1);
    }
}

pub fn apply_track_order(tracks: &mut [TrackRef], keys: &[String]) {
    let ranks: HashMap<_, _> = keys.iter().enumerate().map(|(i, key)| (key, i)).collect();
    tracks.sort_by_cached_key(|track| ranks.get(&track.key()).copied().unwrap_or(usize::MAX));
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Folder {
    Local(PathBuf),
    Drive(String),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OrderScope {
    All,
    Favorites,
    Folder(Folder),
}

#[derive(Deserialize, Serialize)]
pub struct TrackOrder {
    pub scope: OrderScope,
    pub keys: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateInterval {
    Manual,
    Hourly,
    SixHours,
    #[default]
    Daily,
    Weekly,
}

impl UpdateInterval {
    pub const ALL: [Self; 5] = [
        Self::Manual,
        Self::Hourly,
        Self::SixHours,
        Self::Daily,
        Self::Weekly,
    ];

    pub fn duration(self) -> Option<std::time::Duration> {
        let hours = match self {
            Self::Manual => return None,
            Self::Hourly => 1,
            Self::SixHours => 6,
            Self::Daily => 24,
            Self::Weekly => 168,
        };
        Some(std::time::Duration::from_secs(hours * 3_600))
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Manual => lang.text("Elle", "Manual"),
            Self::Hourly => lang.text("Saatte bir", "Every hour"),
            Self::SixHours => lang.text("6 saatte bir", "Every 6 hours"),
            Self::Daily => lang.text("Günde bir", "Daily"),
            Self::Weekly => lang.text("Haftada bir", "Weekly"),
        }
    }
}

impl Folder {
    pub fn source_name(&self, language: Language) -> &'static str {
        match self {
            Self::Local(_) => language.text("Bilgisayar klasörü", "Computer folder"),
            Self::Drive(_) => "Google Drive",
        }
    }

    pub fn fallback_name(&self, language: Language) -> String {
        match self {
            Self::Local(path) => local_name(path),
            Self::Drive(_) => language.text("Drive klasörü", "Drive folder").into(),
        }
    }
}

fn local_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into(),
    )
}

#[derive(Default)]
pub struct FolderScan {
    pub name: String,
    pub tracks: Vec<TrackRef>,
    pub skipped: usize,
}

pub fn scan_local(root: &Path, language: Language) -> Result<FolderScan> {
    anyhow::ensure!(
        root.is_dir(),
        "{}",
        language.text(
            "Klasöre erişilemiyor. Bağlantıyı ve yolu kontrol et.",
            "The folder is unavailable. Check the connection and path."
        )
    );
    let mut skipped = 0;
    let mut tracks = Vec::new();
    let root_name = local_name(root);
    let source = Arc::new(Folder::Local(root.to_owned()));
    let mut folders = HashMap::new();
    for entry in WalkDir::new(root) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        let path = entry.path();
        if !entry.file_type().is_file() || audio_extension(path).is_none() {
            continue;
        }
        let parent = path.parent().unwrap_or(root);
        let relative = parent.strip_prefix(root).unwrap_or(parent);
        let (parent, download_folders, folder_name) =
            folders.entry(relative.to_owned()).or_insert_with(|| {
                let name: Arc<str> = if relative.as_os_str().is_empty() {
                    Arc::from(root_name.as_str())
                } else {
                    Arc::from(relative.to_string_lossy().as_ref())
                };
                let folder = if relative.as_os_str().is_empty() {
                    source.clone()
                } else {
                    Arc::new(Folder::Local(parent.to_owned()))
                };
                let names: Arc<[String]> = std::iter::once(root_name.clone())
                    .chain(
                        relative
                            .iter()
                            .map(|part| part.to_string_lossy().into_owned()),
                    )
                    .collect();
                (folder, names, name)
            });
        tracks.push(Arc::new(Track {
            name: entry.file_name().to_string_lossy().into(),
            folder: folder_name.clone(),
            source: source.clone(),
            parent: parent.clone(),
            download_folders: download_folders.clone(),
            can_download: true,
            location: Location::Local(path.to_owned()),
        }));
    }
    sort_tracks(&mut tracks);
    Ok(FolderScan {
        name: root_name,
        tracks,
        skipped,
    })
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    #[default]
    Off,
    One,
    All,
}

impl Repeat {
    pub fn next_mode(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct PlaybackOptions {
    pub shuffle: bool,
    pub repeat: Repeat,
    pub crossfade: bool,
}

impl Default for PlaybackOptions {
    fn default() -> Self {
        Self {
            shuffle: false,
            repeat: Repeat::Off,
            crossfade: true,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub folders: Vec<Folder>,
    pub drive_names: HashMap<String, String>,
    pub favorites: HashSet<String>,
    pub volume: f32,
    pub playback: PlaybackOptions,
    pub close_to_tray: bool,
    pub language: Language,
    pub appearance: crate::theme::Appearance,
    pub update_repository: String,
    pub update_interval: UpdateInterval,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub track_orders: Vec<TrackOrder>,
    pub download_directory: Option<PathBuf>,
    pub downloads: HashMap<PathBuf, HashMap<String, DownloadedFile>>,
    #[serde(skip_serializing, rename = "local_root")]
    legacy_local_root: Option<PathBuf>,
    #[serde(skip_serializing, rename = "drive_folder")]
    legacy_drive_folder: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            drive_names: HashMap::new(),
            favorites: HashSet::new(),
            volume: 0.65,
            playback: PlaybackOptions::default(),
            close_to_tray: false,
            language: Language::default(),
            appearance: crate::theme::Appearance::default(),
            update_repository: String::new(),
            update_interval: UpdateInterval::default(),
            track_orders: Vec::new(),
            download_directory: None,
            downloads: HashMap::new(),
            legacy_local_root: None,
            legacy_drive_folder: String::new(),
        }
    }
}

pub fn data_directory() -> Result<PathBuf> {
    let root = env::var_os("LOCALAPPDATA")
        .or_else(|| env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".local/share")))
        .context("Ayar klasörü bulunamadı.")?;
    let data = root.join("MixArsivi");
    fs::create_dir_all(&data)?;
    Ok(data)
}

pub fn save_json<T: Serialize>(path: &Path, data: &T) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("Ayar yolu eksik.")?)?;
    serde_json::to_writer_pretty(file.as_file_mut(), data)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

impl Settings {
    pub fn load(path: &Path) -> Result<Self> {
        match File::open(path) {
            Ok(file) => {
                let mut settings: Self = serde_json::from_reader(std::io::BufReader::new(file))?;
                settings.volume = settings.volume.clamp(0.0, 1.0);
                if let Some(path) = settings.legacy_local_root.take() {
                    settings.folders.push(Folder::Local(path));
                }
                if !settings.legacy_drive_folder.is_empty() {
                    settings.folders.push(Folder::Drive(std::mem::take(
                        &mut settings.legacy_drive_folder,
                    )));
                }
                let mut unique = HashSet::new();
                settings
                    .folders
                    .retain(|folder| unique.insert(folder.clone()));
                Ok(settings)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_subfolders_and_persists_favorites() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let subfolder = root.join("Mashup");
        fs::create_dir(&subfolder).unwrap();
        fs::write(subfolder.join("İki Sanatçı.MP3"), []).unwrap();
        fs::write(root.join("not.txt"), []).unwrap();
        let FolderScan {
            tracks, skipped, ..
        } = scan_local(root, Language::Tr).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].folder.as_ref(), "Mashup");
        assert_eq!(*tracks[0].source, Folder::Local(root.to_owned()));
        assert_eq!(*tracks[0].parent, Folder::Local(subfolder));
        assert_eq!(
            tracks[0].download_folders.last().map(String::as_str),
            Some("Mashup")
        );
        assert_eq!(search_key(tracks[0].title()), "iki sanatçi");

        let path = root.join("ayarlar.json");
        let mut settings = Settings::default();
        save_json(&path, &settings).unwrap();
        settings.favorites.insert(tracks[0].key());
        save_json(&path, &settings).unwrap();
        assert!(
            Settings::load(&path)
                .unwrap()
                .favorites
                .contains(&tracks[0].key())
        );
    }

    #[test]
    fn saved_order_survives_a_rescan_and_new_tracks_are_appended() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        for name in ["B.mp3", "C.mp3"] {
            fs::write(root.join(name), []).unwrap();
        }
        let mut tracks = scan_local(root, Language::Tr).unwrap().tracks;
        move_item(&mut tracks, 1, 0);
        let settings_path = root.join("ayarlar.json");
        let mut settings = Settings::default();
        settings.track_orders.push(TrackOrder {
            scope: OrderScope::Folder(Folder::Local(root.to_owned())),
            keys: tracks.iter().map(|track| track.key()).collect(),
        });
        settings.update_interval = UpdateInterval::Manual;
        save_json(&settings_path, &settings).unwrap();
        fs::write(root.join("A.mp3"), []).unwrap();
        let mut rescanned = scan_local(root, Language::Tr).unwrap().tracks;
        let saved = Settings::load(&settings_path).unwrap();
        apply_track_order(&mut rescanned, &saved.track_orders[0].keys);
        assert_eq!(
            rescanned
                .iter()
                .map(|track| track.name.as_str())
                .collect::<Vec<_>>(),
            ["C.mp3", "B.mp3", "A.mp3"]
        );
        assert_eq!(saved.update_interval.duration(), None);
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;

    #[test]
    fn keeps_legacy_folders_favorites_and_volume() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ayarlar.json");
        fs::write(
            &path,
            r#"{"local_root":"Muzik","drive_folder":"123abc","favorites":["drive:track"],"volume":0.4}"#,
        ).unwrap();
        let mut settings = Settings::load(&path).unwrap();
        assert_eq!(
            settings.folders,
            [
                Folder::Local("Muzik".into()),
                Folder::Drive("123abc".into()),
            ]
        );
        assert!(settings.favorites.contains("drive:track"));
        assert_eq!(settings.volume, 0.4);
        settings.folders.push(Folder::Local("Diger".into()));
        settings.close_to_tray = true;
        settings.appearance.choice = crate::theme::Choice::Oled;
        settings.playback.shuffle = true;
        settings.playback.repeat = Repeat::All;
        save_json(&path, &settings).unwrap();
        let reopened = Settings::load(&path).unwrap();
        assert_eq!(reopened.folders, settings.folders);
        assert_eq!(reopened.playback.repeat, Repeat::All);
        assert!(reopened.playback.shuffle);
        assert_eq!(reopened.appearance.choice, crate::theme::Choice::Oled);
        assert!(reopened.close_to_tray);
        assert!(!fs::read_to_string(path).unwrap().contains("local_root"));
    }
}
