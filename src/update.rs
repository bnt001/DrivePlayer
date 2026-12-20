use crate::language::Language;
use anyhow::{Context, Result, ensure};
#[cfg(windows)]
use reqwest::header::{ACCEPT, LOCATION};
use reqwest::{Client, StatusCode, redirect};
use semver::Version;
use serde::Deserialize;
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILTIN_REPOSITORY: Option<&str> = option_env!("DRIVE_PLAYER_UPDATE_REPOSITORY");
const INSTALLER_NAME: &str = "Drive_Player_Setup_x64.exe";
const MAX_INSTALLER_SIZE: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository(String);

impl Repository {
    pub fn parse(input: &str) -> Option<Self> {
        let input = input.trim().trim_end_matches('/');
        let path = input
            .strip_prefix("https://github.com/")
            .or_else(|| input.strip_prefix("github.com/"))
            .unwrap_or(input);
        let path = path.strip_suffix(".git").unwrap_or(path);
        let (owner, name) = path.split_once('/')?;
        (owner.len() <= 39
            && owner
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            && owner
                .as_bytes()
                .last()
                .is_some_and(u8::is_ascii_alphanumeric)
            && owner
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && (1..=100).contains(&name.len())
            && !matches!(name, "." | "..")
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte)))
        .then(|| Self(path.to_owned()))
    }

    pub fn name(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: Version,
    pub size: u64,
    #[cfg(any(windows, test))]
    asset_url: String,
    #[cfg(windows)]
    repository: Repository,
    #[cfg(any(windows, test))]
    digest: [u8; 32],
}

#[derive(Deserialize)]
struct PublishedRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    id: u64,
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Current,
    Available(Release),
    #[cfg(windows)]
    Downloading(Release, std::sync::Arc<std::sync::atomic::AtomicU64>),
    #[cfg(windows)]
    Installing,
}

impl Status {
    pub fn busy(&self) -> bool {
        !matches!(self, Self::Idle | Self::Current | Self::Available(_))
    }
}

fn client(policy: redirect::Policy) -> Result<Client> {
    Ok(Client::builder()
        .user_agent(format!("Drive-Player/{CURRENT_VERSION}"))
        .https_only(true)
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(180))
        .redirect(policy)
        .build()?)
}

pub async fn check(repository: Repository, lang: Language) -> Result<Option<Release>> {
    let request = client(redirect::Policy::none())?
        .get(format!(
            "https://api.github.com/repos/{}/releases/latest",
            repository.name()
        ))
        .header("Accept", "application/vnd.github+json");
    #[cfg(windows)]
    let request = authorize(request, key(&repository, lang)?.as_deref());
    let response = request
        .send()
        .await
        .map_err(reqwest::Error::without_url)
        .context(lang.text("GitHub’a bağlanılamadı.", "Could not connect to GitHub."))?;
    ensure!(
        response.status() != StatusCode::NOT_FOUND,
        "{}",
        lang.text(
            "Bu depoda erişilebilir bir sürüm bulunamadı. Özel depolar için erişim anahtarını kontrol et.",
            "No accessible release was found. For private repositories, check the access token.",
        )
    );
    let published: PublishedRelease = response
        .error_for_status()
        .map_err(reqwest::Error::without_url)?
        .json()
        .await
        .map_err(reqwest::Error::without_url)?;
    let current = Version::parse(CURRENT_VERSION)?;
    select_release(&repository, published, &current, lang)
}

fn select_release(
    repository: &Repository,
    published: PublishedRelease,
    current: &Version,
    lang: Language,
) -> Result<Option<Release>> {
    if published.draft || published.prerelease {
        return Ok(None);
    }
    let tag = published.tag_name.as_str();
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).context(lang.text(
        "Sürüm etiketi v0.5.0 biçiminde olmalı.",
        "The release tag must look like v0.5.0.",
    ))?;
    if !version.pre.is_empty() || !version.cmp_precedence(current).is_gt() {
        return Ok(None);
    }
    let asset = published
        .assets
        .into_iter()
        .find(|item| item.name == INSTALLER_NAME && item.state == "uploaded")
        .context(lang.text(
            "Sürümde Windows x64 kurulum dosyası eksik.",
            "The Windows x64 installer is missing from this release.",
        ))?;
    ensure!(
        asset.id > 0 && (1..=MAX_INSTALLER_SIZE).contains(&asset.size),
        "{}",
        lang.text(
            "Kurulum dosyasının boyutu geçersiz.",
            "The installer has an invalid size.",
        )
    );
    let digest = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .context(lang.text(
            "Kurulum dosyasının SHA-256 özeti eksik veya geçersiz.",
            "The installer has no valid SHA-256 digest.",
        ))?;
    #[cfg(not(any(windows, test)))]
    let _ = (repository, digest);
    #[cfg(any(windows, test))]
    let digest = {
        let mut bytes = [0; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&digest[index * 2..index * 2 + 2], 16)?;
        }
        bytes
    };
    Ok(Some(Release {
        version,
        size: asset.size,
        #[cfg(any(windows, test))]
        asset_url: format!(
            "https://api.github.com/repos/{}/releases/assets/{}",
            repository.name(),
            asset.id
        ),
        #[cfg(windows)]
        repository: repository.clone(),
        #[cfg(any(windows, test))]
        digest,
    }))
}

#[cfg(any(windows, test))]
fn verify(release: &Release, bytes: u64, digest: &[u8], lang: Language) -> Result<()> {
    ensure!(
        bytes == release.size && digest == release.digest,
        "{}",
        lang.text(
            "İndirilen kurulum dosyası doğrulanamadı.",
            "The downloaded installer could not be verified.",
        )
    );
    Ok(())
}

#[cfg(windows)]
fn key_entry(repository: &Repository) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(
        "Drive Player GitHub updates",
        &repository.name().to_ascii_lowercase(),
    )
}

#[cfg(windows)]
fn key(repository: &Repository, lang: Language) -> Result<Option<String>> {
    match key_entry(repository).and_then(|entry| entry.get_password()) {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => anyhow::bail!(
            "{}",
            lang.text(
                "GitHub erişim anahtarı Windows Kimlik Bilgileri Yöneticisi’nden okunamadı.",
                "The GitHub access token could not be read from Windows Credential Manager.",
            )
        ),
    }
}

#[cfg(windows)]
pub fn save_key(repository: &Repository, value: &str, lang: Language) -> Result<()> {
    let value = value.trim();
    ensure!(
        !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_graphic()),
        "{}",
        lang.text(
            "Geçerli bir GitHub erişim anahtarı gir.",
            "Enter a valid GitHub access token."
        )
    );
    key_entry(repository)
        .and_then(|entry| entry.set_password(value))
        .map_err(|_| {
            anyhow::anyhow!(
                "{}",
                lang.text(
                    "GitHub erişim anahtarı kaydedilemedi.",
                    "The GitHub access token could not be saved."
                )
            )
        })
}

#[cfg(windows)]
pub fn remove_key(repository: &Repository, lang: Language) -> Result<()> {
    match key_entry(repository).and_then(|entry| entry.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => anyhow::bail!(
            "{}",
            lang.text(
                "GitHub erişim anahtarı kaldırılamadı.",
                "The GitHub access token could not be removed.",
            )
        ),
    }
}

#[cfg(windows)]
fn authorize(request: reqwest::RequestBuilder, key: Option<&str>) -> reqwest::RequestBuilder {
    match key {
        Some(key) => request.bearer_auth(key),
        None => request,
    }
}

#[cfg(any(windows, test))]
fn release_cdn(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
}

#[cfg(windows)]
async fn open_asset(release: &Release, lang: Language) -> Result<reqwest::Response> {
    let key = key(&release.repository, lang)?;
    let request = client(redirect::Policy::none())?
        .get(&release.asset_url)
        .header(ACCEPT, "application/octet-stream");
    let response = authorize(request, key.as_deref())
        .send()
        .await
        .map_err(reqwest::Error::without_url)?;
    if !response.status().is_redirection() {
        return Ok(response
            .error_for_status()
            .map_err(reqwest::Error::without_url)?);
    }

    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| url::Url::parse(value).ok())
        .filter(release_cdn)
        .context(lang.text(
            "GitHub geçersiz bir indirme adresi döndürdü.",
            "GitHub returned an invalid download address.",
        ))?;
    let cdn = client(redirect::Policy::custom(|attempt| {
        if attempt.previous().len() < 5 && release_cdn(attempt.url()) {
            attempt.follow()
        } else {
            attempt.error("Unexpected release asset redirect")
        }
    }))?;
    Ok(cdn
        .get(location)
        .send()
        .await
        .map_err(reqwest::Error::without_url)?
        .error_for_status()
        .map_err(reqwest::Error::without_url)?)
}

#[cfg(windows)]
pub async fn download(
    release: Release,
    cache: std::path::PathBuf,
    progress: std::sync::Arc<std::sync::atomic::AtomicU64>,
    lang: Language,
) -> Result<tempfile::TempPath> {
    use sha2::{Digest, Sha256};
    use std::sync::atomic::Ordering;
    use tokio::io::AsyncWriteExt;

    tokio::fs::create_dir_all(&cache).await?;
    let file = tempfile::Builder::new()
        .prefix("setup-")
        .suffix(".exe")
        .tempfile_in(&cache)?;
    let mut output = tokio::fs::File::from_std(file.reopen()?);
    let mut response = open_asset(&release, lang).await?;
    let mut hash = Sha256::new();
    let mut total = 0;
    while let Some(bytes) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        total += bytes.len() as u64;
        ensure!(
            total <= release.size,
            "{}",
            lang.text(
                "Kurulum dosyasının boyutu beklenenden büyük.",
                "The installer is larger than expected."
            )
        );
        output.write_all(&bytes).await?;
        hash.update(&bytes);
        progress.store(total, Ordering::Relaxed);
    }
    verify(&release, total, &hash.finalize(), lang)?;
    output.sync_all().await?;
    drop(output);
    Ok(file.into_temp_path())
}

#[cfg(windows)]
pub fn install(file: tempfile::TempPath) -> Result<()> {
    std::process::Command::new(file.as_os_str())
        .arg(format!("/UPDATE_PID={}", std::process::id()))
        .spawn()?;
    let _ = file.keep();
    Ok(())
}

#[cfg(windows)]
pub fn clean_downloads(cache: &std::path::Path) {
    if let Ok(entries) = std::fs::read_dir(cache) {
        for entry in entries.flatten() {
            if let Ok(name) = entry.file_name().into_string()
                && name.starts_with("setup-")
                && name.ends_with(".exe")
                && let Ok(metadata) = entry.metadata()
                && metadata.is_file()
                && metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.elapsed().ok())
                    .is_some_and(|age| age > Duration::from_secs(24 * 60 * 60))
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn accepts_only_github_repository_coordinates() {
        assert_eq!(
            Repository::parse("https://github.com/me/DrivePlayer.git/")
                .unwrap()
                .name(),
            "me/DrivePlayer"
        );
        for invalid in [
            "https://example.com/me/repo",
            "me/../repo",
            "me/..",
            "me/repo?x=12",
            "me/repo%2Fnew",
            "@me/repo",
            "-me/repo",
        ] {
            assert!(Repository::parse(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn only_new_stable_installers_with_matching_digest_are_accepted() {
        let repository = Repository::parse("me/player").unwrap();
        let current = Version::parse("0.5.0").unwrap();
        let payload = b"a fake installer for verification";
        let hash = Sha256::digest(payload);
        let release = |tag: &str, digest: Option<String>| PublishedRelease {
            tag_name: tag.into(),
            assets: vec![ReleaseAsset {
                id: 121,
                name: INSTALLER_NAME.into(),
                state: "uploaded".into(),
                size: payload.len() as u64,
                digest,
            }],
            draft: false,
            prerelease: false,
        };
        let digest = format!("sha256:{hash:x}");
        let lang = Language::En;
        assert!(
            select_release(&repository, release("v0.5.0", None), &current, lang)
                .unwrap()
                .is_none()
        );
        assert!(
            select_release(&repository, release("v0.6.0-rc.1", None), &current, lang)
                .unwrap()
                .is_none()
        );
        assert!(select_release(&repository, release("v0.6.0", None), &current, lang).is_err());
        let newer = select_release(&repository, release("v0.6.0", Some(digest)), &current, lang)
            .unwrap()
            .unwrap();
        assert_eq!(
            newer.asset_url,
            "https://api.github.com/repos/me/player/releases/assets/121"
        );
        let size = payload.len() as u64;
        assert!(verify(&newer, size, &hash, lang).is_ok());
        assert!(verify(&newer, size - 1, &hash, lang).is_err());
        assert!(verify(&newer, size, &Sha256::digest(b"wrong"), lang).is_err());
    }

    #[test]
    fn installer_redirects_are_limited_to_the_github_cdn() {
        let allowed =
            url::Url::parse("https://release-assets.githubusercontent.com/path?signature=test")
                .unwrap();
        assert!(release_cdn(&allowed));
        for invalid in [
            "https://github.com/path",
            "https://release-assets.githubusercontent.com.example.com/path",
            "http://release-assets.githubusercontent.com/path",
            "https://user@objects.githubusercontent.com/path",
            "https://objects.githubusercontent.com:8000/path",
        ] {
            assert!(!release_cdn(&url::Url::parse(invalid).unwrap()));
        }
    }
}
