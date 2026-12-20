use crate::{
    language::Language,
    library::{Folder, FolderScan, Location, Track, audio_extension, sort_tracks},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{
    Client, StatusCode,
    header::{AUTHORIZATION, CONTENT_RANGE, CONTENT_TYPE, HeaderMap, HeaderValue, LOCATION, RANGE},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashSet, VecDeque},
    fs::File,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use stream_download::{
    Settings, StreamDownload, http::HttpStream, storage::temp::TempStorageProvider,
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{Instant, timeout},
};
use url::Url;

const READ_SCOPE: &str = "https://www.googleapis.com/auth/drive.readonly";
const WRITE_SCOPE: &str = "https://www.googleapis.com/auth/drive";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const FILES_URL: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD_URL: &str = "https://www.googleapis.com/upload/drive/v3/files";
const CHUNK_SIZE: usize = 1024 * 1024;
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";

#[derive(Deserialize, Serialize)]
pub struct DesktopConfig {
    installed: Credentials,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Credentials {
    client_id: String,
    client_secret: String,
}

impl DesktopConfig {
    pub fn read(path: &Path, lang: Language) -> Result<Self> {
        let file = File::open(path).context(lang.text(
            "OAuth JSON dosyası açılamadı.",
            "The OAuth JSON file could not be opened.",
        ))?;
        let config: Self = serde_json::from_reader(std::io::BufReader::new(file))
            .context(Self::invalid_file(lang))?;
        config.validate(lang)
    }

    fn invalid_file(lang: Language) -> &'static str {
        lang.text(
            "Google Cloud’dan indirilen Masaüstü uygulaması OAuth JSON dosyasını seç.",
            "Select the Desktop app OAuth JSON downloaded from Google Cloud.",
        )
    }

    fn validate(self, lang: Language) -> Result<Self> {
        ensure!(
            self.installed
                .client_id
                .ends_with(".apps.googleusercontent.com")
                && !self.installed.client_secret.is_empty(),
            "{}",
            lang.text(
                "OAuth dosyasındaki istemci bilgileri eksik.",
                "The OAuth client details are missing."
            )
        );
        Ok(self)
    }

    pub fn configured(
        personal: Option<&Path>,
        beside_exe: Option<&Path>,
        lang: Language,
    ) -> Result<Option<Self>> {
        if let Some(file) = personal
            .map(|path| path.join("google-oauth.json"))
            .filter(|path| path.is_file())
        {
            return Self::read(&file, lang).map(Some);
        }
        if let Some(directory) = beside_exe {
            for name in ["DrivePlayer.Google.json", "MixArsivi.Google.json"] {
                let file = directory.join(name);
                if file.is_file() {
                    return Self::read(&file, lang).map(Some);
                }
            }
        }
        option_env!("DRIVE_PLAYER_GOOGLE_OAUTH_JSON")
            .filter(|json| !json.trim().is_empty())
            .or(option_env!("MIX_ARSIVI_GOOGLE_OAUTH_JSON"))
            .map(|json| {
                let config: Self = serde_json::from_str(json).context(Self::invalid_file(lang))?;
                config.validate(lang)
            })
            .transpose()
    }

    pub fn credentials(&self) -> Credentials {
        self.installed.clone()
    }
}

struct Session {
    access: String,
    expires_at: Instant,
    refresh: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
    scope: Option<String>,
}

impl TokenResponse {
    fn session(self, old_refresh: Option<String>, lang: Language) -> Result<Session> {
        if let Some(scope) = &self.scope {
            ensure!(
                scope
                    .split_whitespace()
                    .any(|value| matches!(value, READ_SCOPE | WRITE_SCOPE)),
                "{}",
                lang.text(
                    "Google Drive okuma izni verilmedi.",
                    "Google Drive read access was not granted."
                )
            );
        }
        ensure!(
            !self.access_token.is_empty(),
            "{}",
            lang.text(
                "Google oturum açma yanıtı eksik.",
                "The Google sign-in response was incomplete."
            )
        );
        Ok(Session {
            access: self.access_token,
            expires_at: Instant::now()
                + Duration::from_secs(self.expires_in.saturating_sub(60).min(86_400)),
            refresh: self.refresh_token.or(old_refresh),
        })
    }
}

pub struct Drive {
    credentials: Credentials,
    http: Client,
    session: tokio::sync::Mutex<Option<Session>>,
}

pub enum UploadResult {
    NeedsPermission,
    Finished {
        uploaded: usize,
        errors: Vec<String>,
    },
}

#[derive(Deserialize)]
struct GeneratedIds {
    ids: Vec<String>,
}

#[derive(Deserialize)]
struct About {
    user: DriveUser,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveUser {
    permission_id: String,
}

impl Drive {
    pub fn new(credentials: Credentials) -> Result<Self> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .read_timeout(Duration::from_secs(20))
            .build()?;
        Ok(Self {
            credentials,
            http,
            session: tokio::sync::Mutex::new(None),
        })
    }

    pub fn has_saved_login(&self) -> bool {
        self.stored_refresh().is_some()
    }

    #[cfg(windows)]
    fn credential_entry(&self) -> keyring::Result<keyring::Entry> {
        keyring::Entry::new("Mix Arsivi", &self.credentials.client_id)
    }

    #[cfg(windows)]
    fn stored_refresh(&self) -> Option<String> {
        self.credential_entry().ok()?.get_password().ok()
    }

    #[cfg(not(windows))]
    fn stored_refresh(&self) -> Option<String> {
        None
    }

    #[cfg(windows)]
    fn store_refresh(&self, refresh: &str) -> bool {
        self.credential_entry()
            .and_then(|entry| entry.set_password(refresh))
            .is_ok()
    }

    #[cfg(not(windows))]
    fn store_refresh(&self, _refresh: &str) -> bool {
        false
    }

    pub async fn sign_out(&self, _lang: Language) -> Result<()> {
        *self.session.lock().await = None;
        #[cfg(windows)]
        match self.credential_entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(error) => {
                return Err(error).context(_lang.text(
                    "Kayıtlı Google oturumu silinemedi.",
                    "The saved Google session could not be removed.",
                ));
            }
        }
        Ok(())
    }

    pub async fn sign_in(&self, write: bool, lang: Language) -> Result<bool> {
        let previous_user = if write {
            let token = self.access_token(lang).await?;
            Some(self.current_user(&token).await?)
        } else {
            None
        };
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let redirect = format!("http://127.0.0.1:{}/", listener.local_addr()?.port());
        let verifier = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let state = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut auth = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")?;
        auth.query_pairs_mut().extend_pairs([
            ("client_id", self.credentials.client_id.as_str()),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", if write { WRITE_SCOPE } else { READ_SCOPE }),
            ("access_type", "offline"),
            ("prompt", "consent select_account"),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ]);
        open::that_detached(auth.as_str()).context(lang.text(
            "Google giriş sayfası açılamadı.",
            "The Google sign-in page could not be opened.",
        ))?;
        let code = timeout(
            Duration::from_secs(150),
            wait_for_code(listener, &state, lang),
        )
        .await
        .context(lang.text(
            "Google giriş süresi doldu. Tekrar deneyebilirsin.",
            "Google sign-in timed out. Try again.",
        ))??;
        let token = self
            .exchange(
                &[
                    ("grant_type", "authorization_code"),
                    ("code", &code),
                    ("redirect_uri", &redirect),
                    ("code_verifier", &verifier),
                ],
                lang,
            )
            .await?;
        if write {
            ensure!(
                token.scope.as_deref().is_some_and(|scope| scope
                    .split_whitespace()
                    .any(|value| value == WRITE_SCOPE)),
                "{}",
                lang.text(
                    "Google Drive yazma izni verilmedi.",
                    "Google Drive write access was not granted."
                )
            );
        }
        let session = token.session(None, lang)?;
        if let Some(previous_user) = previous_user {
            ensure!(
                self.current_user(&session.access).await? == previous_user,
                "{}",
                lang.text(
                    "Yükleme iznini Drive Player’a bağlı olan Google hesabıyla ver.",
                    "Grant upload access with the Google account connected to Drive Player."
                )
            );
        }
        let stored = session
            .refresh
            .as_deref()
            .is_some_and(|refresh| self.store_refresh(refresh));
        *self.session.lock().await = Some(session);
        Ok(stored)
    }

    async fn current_user(&self, token: &str) -> Result<String> {
        let about: About = self
            .http
            .get("https://www.googleapis.com/drive/v3/about")
            .query(&[("fields", "user(permissionId)")])
            .bearer_auth(token)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(about.user.permission_id)
    }

    async fn exchange(&self, fields: &[(&str, &str)], lang: Language) -> Result<TokenResponse> {
        let mut form = vec![
            ("client_id", self.credentials.client_id.as_str()),
            ("client_secret", self.credentials.client_secret.as_str()),
        ];
        form.extend_from_slice(fields);
        let response = self
            .http
            .post(TOKEN_URL)
            .form(&form)
            .send()
            .await
            .context(lang.text(
                "Google oturum servisine ulaşılamadı.",
                "The Google sign-in service could not be reached.",
            ))?;
        if response.status() == StatusCode::BAD_REQUEST
            || response.status() == StatusCode::UNAUTHORIZED
        {
            bail!(
                "{}",
                lang.text(
                    "Google oturumu açılamadı. Uygulama erişimini kontrol edip yeniden giriş yap.",
                    "Google sign-in failed. Check the app’s access and sign in again."
                )
            );
        }
        Ok(response.error_for_status()?.json().await?)
    }

    async fn access_token(&self, lang: Language) -> Result<String> {
        let mut current = self.session.lock().await;
        if let Some(session) = current.as_ref()
            && Instant::now() < session.expires_at
        {
            return Ok(session.access.clone());
        }
        let refresh = current
            .as_ref()
            .and_then(|session| session.refresh.clone())
            .or_else(|| self.stored_refresh())
            .context(lang.text(
                "Önce Kaynaklar bölümünden Google’a giriş yap.",
                "Sign in with Google in Sources first.",
            ))?;
        let response = self
            .exchange(
                &[("grant_type", "refresh_token"), ("refresh_token", &refresh)],
                lang,
            )
            .await?;
        if let Some(new_refresh) = &response.refresh_token {
            self.store_refresh(new_refresh);
        }
        let next = response.session(Some(refresh), lang)?;
        let token = next.access.clone();
        *current = Some(next);
        Ok(token)
    }

    pub async fn scan(&self, folder: &str, lang: Language) -> Result<FolderScan> {
        ensure!(
            valid_id(folder),
            "{}",
            lang.text("Geçersiz Drive klasör kimliği.", "Invalid Drive folder ID.")
        );
        let token = self.access_token(lang).await?;
        let folder_url = format!("{FILES_URL}/{folder}");
        let root: DriveEntry = self
            .http
            .get(folder_url)
            .bearer_auth(&token)
            .query(&[
                ("fields", "id,name,mimeType"),
                ("supportsAllDrives", "true"),
            ])
            .send()
            .await?
            .error_for_status()
            .context(lang.text(
                "Drive klasörü açılamadı. Klasör bağlantısını ve Google hesabını kontrol et.",
                "The Drive folder could not be opened. Check the folder link and Google account.",
            ))?
            .json()
            .await?;
        ensure!(
            root.mime_type == FOLDER_MIME,
            "{}",
            lang.text(
                "Bu Drive bağlantısı bir klasöre ait olmalı.",
                "This Drive link must point to a folder."
            )
        );
        let folder_name = root.name;
        let source = Arc::new(Folder::Drive(folder.to_owned()));
        let mut pending = VecDeque::from([(root.id, vec![folder_name.clone()])]);
        let mut seen = HashSet::new();
        let mut tracks = Vec::new();
        while let Some((id, folders)) = pending.pop_front() {
            if !seen.insert(id.clone()) {
                continue;
            }
            let name: Arc<str> = folders.join(" / ").into();
            let parent = if folders.len() == 1 {
                source.clone()
            } else {
                Arc::new(Folder::Drive(id.clone()))
            };
            let download_folders: Arc<[String]> = folders.clone().into();
            let mut page_token = String::new();
            loop {
                ensure!(
                    valid_id(&id),
                    "{}",
                    lang.text(
                        "Drive geçersiz bir klasör kimliği döndürdü.",
                        "Drive returned an invalid folder ID."
                    )
                );
                let query = format!("'{id}' in parents and trashed = false");
                let mut request = self.http.get(FILES_URL).bearer_auth(&token).query(&[
                    ("q", query.as_str()),
                    ("pageSize", "1000"),
                    (
                        "fields",
                        "nextPageToken,files(id,name,mimeType,size,capabilities(canDownload))",
                    ),
                    ("supportsAllDrives", "true"),
                    ("includeItemsFromAllDrives", "true"),
                ]);
                if !page_token.is_empty() {
                    request = request.query(&[("pageToken", &page_token)]);
                }
                let page: FilePage = request
                    .send()
                    .await?
                    .error_for_status()
                    .context(lang.text(
                        "Drive’daki dosyalar listelenemedi.",
                        "Drive files could not be listed.",
                    ))?
                    .json()
                    .await?;
                for entry in page.files {
                    if entry.mime_type == FOLDER_MIME {
                        let mut subfolders = folders.clone();
                        subfolders.push(entry.name);
                        pending.push_back((entry.id, subfolders));
                    } else if !entry.mime_type.starts_with("application/vnd.google-apps.")
                        && audio_extension(Path::new(&entry.name)).is_some()
                        && valid_id(&entry.id)
                        && let Some(size) = entry.size.and_then(|size| size.parse::<u64>().ok())
                        && size > 0
                    {
                        tracks.push(std::sync::Arc::new(Track {
                            name: entry.name,
                            folder: name.clone(),
                            source: source.clone(),
                            parent: parent.clone(),
                            download_folders: download_folders.clone(),
                            can_download: entry
                                .capabilities
                                .and_then(|item| item.can_download)
                                .unwrap_or(true),
                            location: Location::Drive { id: entry.id, size },
                        }));
                    }
                }
                match page.next_page_token {
                    Some(next) if !next.is_empty() => page_token = next,
                    _ => break,
                }
            }
        }
        sort_tracks(&mut tracks);
        Ok(FolderScan {
            name: folder_name,
            tracks,
            skipped: 0,
        })
    }

    pub async fn open_audio(
        &self,
        id: &str,
        lang: Language,
    ) -> Result<StreamDownload<TempStorageProvider>> {
        ensure!(
            valid_id(id),
            "{}",
            lang.text("Geçersiz Drive dosya kimliği.", "Invalid Drive file ID.")
        );
        let token = self.access_token(lang).await?;
        let mut auth = HeaderValue::from_str(&format!("Bearer {token}"))?;
        auth.set_sensitive(true);
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, auth);
        let client = Client::builder()
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(8))
            .read_timeout(Duration::from_secs(12))
            .build()?;
        let url = Url::parse(&format!(
            "{FILES_URL}/{id}?alt=media&supportsAllDrives=true"
        ))?;
        open_audio_stream(client, url, lang).await
    }

    pub async fn download(
        &self,
        id: &str,
        target: &mut tokio::fs::File,
        lang: Language,
    ) -> Result<u64> {
        ensure!(
            valid_id(id),
            "{}",
            lang.text("Geçersiz Drive dosya kimliği.", "Invalid Drive file ID.")
        );
        let token = self.access_token(lang).await?;
        let response = self
            .http
            .get(format!("{FILES_URL}/{id}"))
            .query(&[("alt", "media"), ("supportsAllDrives", "true")])
            .bearer_auth(token)
            .send()
            .await?
            .error_for_status()
            .context(lang.text(
                "Drive dosyası indirilemedi.",
                "The Drive file could not be downloaded.",
            ))?;
        save_media_response(response, target).await
    }

    pub async fn upload(
        &self,
        folder: &str,
        paths: &[PathBuf],
        lang: Language,
    ) -> Result<UploadResult> {
        ensure!(
            valid_id(folder),
            "{}",
            lang.text("Geçersiz Drive klasörü.", "Invalid Drive folder.")
        );
        let mut file_ids = Vec::with_capacity(paths.len());
        for batch in paths.chunks(100) {
            let token = self.access_token(lang).await?;
            let response = self
                .http
                .get(format!("{FILES_URL}/generateIds"))
                .bearer_auth(&token)
                .query(&[("count", batch.len())])
                .send()
                .await?;
            if response.status() == StatusCode::FORBIDDEN {
                let error: serde_json::Value = response.json().await?;
                if missing_write_scope(&error) {
                    return Ok(UploadResult::NeedsPermission);
                }
                bail!(
                    "{}",
                    lang.text(
                        "Google Drive yeni dosya oluşturmaya izin vermedi.",
                        "Google Drive refused to create new files."
                    )
                );
            }
            let ids: GeneratedIds = response.error_for_status()?.json().await?;
            ensure!(
                ids.ids.len() == batch.len() && ids.ids.iter().all(|id| valid_id(id)),
                "{}",
                lang.text(
                    "Drive geçersiz dosya kimliği döndürdü.",
                    "Drive returned an invalid file ID."
                )
            );
            file_ids.extend(ids.ids);
        }
        let mut uploaded = 0;
        let mut errors = Vec::new();
        for (path, id) in paths.iter().zip(file_ids) {
            match self.upload_file(folder, path, &id, lang).await {
                Ok(()) => uploaded += 1,
                Err(error) => errors.push(format!(
                    "{}: {error:#}",
                    path.file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                )),
            }
        }
        Ok(UploadResult::Finished { uploaded, errors })
    }

    async fn upload_file(&self, folder: &str, path: &Path, id: &str, lang: Language) -> Result<()> {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .context(lang.text("Dosya adı okunamadı.", "The filename could not be read."))?;
        let mime = match audio_extension(path) {
            Some("mp3") => "audio/mpeg",
            Some("m4a") => "audio/mp4",
            Some("flac") => "audio/flac",
            Some("wav") => "audio/wav",
            Some("ogg") => "audio/ogg",
            Some("aac") => "audio/aac",
            _ => bail!(
                "{}",
                lang.text("Desteklenmeyen ses biçimi.", "Unsupported audio format.")
            ),
        };
        let mut file = tokio::fs::File::open(path).await?;
        let metadata = file.metadata().await?;
        let size = metadata.len();
        ensure!(
            metadata.is_file() && size > 0,
            "{}",
            lang.text(
                "Geçerli bir ses dosyası seç.",
                "Choose a nonempty audio file."
            )
        );
        let upload =
            serde_json::json!({ "id": id, "name": name, "parents": [folder], "mimeType": mime });
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(90))
            .build()?;
        let destination_error = lang.text(
            "Yükleme başlatılamadı. Klasöre dosya ekleme iznini ve Drive kotanı kontrol et.",
            "Could not start the upload. Check the folder’s write permissions and Drive quota.",
        );
        for attempt in 0..2 {
            let token = self.access_token(lang).await?;
            let response = client
                .post(UPLOAD_URL)
                .bearer_auth(&token)
                .query(&[("uploadType", "resumable"), ("supportsAllDrives", "true")])
                .header("X-Upload-Content-Type", mime)
                .header("X-Upload-Content-Length", size)
                .json(&upload)
                .send()
                .await
                .map_err(reqwest::Error::without_url)?;
            if attempt > 0 && response.status() == StatusCode::CONFLICT {
                return Ok(());
            }
            let response = response
                .error_for_status()
                .map_err(reqwest::Error::without_url)
                .context(destination_error)?;
            let session = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| Url::parse(value).ok())
                .filter(valid_upload_url)
                .context(destination_error)?;
            file.rewind().await?;
            match upload_content(&client, &session, &mut file, size, mime).await {
                Ok(()) => return Ok(()),
                Err(error)
                    if attempt == 0
                        && error.downcast_ref::<reqwest::Error>().is_some_and(|error| {
                            error.is_timeout()
                                || error.is_request()
                                || error.status().is_some_and(|status| {
                                    status.is_server_error()
                                        || status == StatusCode::TOO_MANY_REQUESTS
                                })
                        }) =>
                {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!("an upload either returns its result or retries once")
    }
}

fn missing_write_scope(error: &serde_json::Value) -> bool {
    [
        ("/error/errors", "insufficientPermissions"),
        ("/error/details", "ACCESS_TOKEN_SCOPE_INSUFFICIENT"),
    ]
    .into_iter()
    .any(|(pointer, reason)| {
        error
            .pointer(pointer)
            .and_then(serde_json::Value::as_array)
            .is_some_and(|entries| {
                entries
                    .iter()
                    .any(|item| item["reason"].as_str() == Some(reason))
            })
    })
}

fn valid_upload_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some("www.googleapis.com" | "upload.drive.google.com")
        )
        && url.path() == "/upload/drive/v3/files"
}

async fn upload_content(
    client: &Client,
    session: &Url,
    file: &mut tokio::fs::File,
    size: u64,
    mime: &str,
) -> Result<()> {
    let mut offset = 0;
    while offset < size {
        let length = (size - offset).min(CHUNK_SIZE as u64);
        let mut chunk = vec![0; length as usize];
        file.read_exact(&mut chunk).await?;
        let last = offset + length - 1;
        let response = client
            .put(session.clone())
            .header(CONTENT_TYPE, mime)
            .header(CONTENT_RANGE, format!("bytes {offset}-{last}/{size}"))
            .body(chunk)
            .send()
            .await
            .map_err(reqwest::Error::without_url)?
            .error_for_status()
            .map_err(reqwest::Error::without_url)?;
        offset += length;
        if offset == size && matches!(response.status(), StatusCode::OK | StatusCode::CREATED) {
            return Ok(());
        }
        let confirmed = response
            .headers()
            .get(RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("bytes=0-"))
            .and_then(|value| value.parse::<u64>().ok());
        ensure!(
            response.status().as_u16() == 308 && confirmed == Some(last) && offset < size,
            "Google Drive did not confirm the uploaded file range."
        );
    }
    bail!("Google Drive did not confirm upload completion.");
}

async fn save_media_response(
    mut response: reqwest::Response,
    target: &mut tokio::fs::File,
) -> Result<u64> {
    let mut bytes = 0_u64;
    while let Some(chunk) = response.chunk().await? {
        target.write_all(&chunk).await?;
        bytes += chunk.len() as u64;
    }
    Ok(bytes)
}

async fn open_audio_stream(
    client: Client,
    url: Url,
    lang: Language,
) -> Result<StreamDownload<TempStorageProvider>> {
    let source = HttpStream::new(client, url).await.map_err(|error| {
        anyhow::anyhow!(
            "{} {error}",
            lang.text(
                "Drive parçası açılamadı.",
                "The Drive track could not be opened."
            )
        )
    })?;
    StreamDownload::from_stream(source, TempStorageProvider::default(), Settings::default())
        .await
        .map_err(|error| {
            anyhow::anyhow!(
                "{} {error}",
                lang.text(
                    "Ses akışı başlatılamadı.",
                    "Audio streaming could not be started."
                )
            )
        })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FilePage {
    next_page_token: Option<String>,
    #[serde(default)]
    files: Vec<DriveEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveEntry {
    id: String,
    name: String,
    mime_type: String,
    size: Option<String>,
    capabilities: Option<Capabilities>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Capabilities {
    can_download: Option<bool>,
}

pub fn folder_url(id: &str) -> Option<String> {
    if id == "root" {
        Some("https://drive.google.com/drive/my-drive".into())
    } else {
        valid_id(id).then(|| format!("https://drive.google.com/drive/folders/{id}"))
    }
}

fn valid_id(id: &str) -> bool {
    (1..=160).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

pub fn folder_id(input: &str, lang: Language) -> Result<String> {
    let input = input.trim();
    if valid_id(input) {
        return Ok(input.to_owned());
    }
    if let Ok(url) = Url::parse(input)
        && url.scheme() == "https"
        && url.host_str() == Some("drive.google.com")
        && let Some(mut path) = url.path_segments()
        && path.any(|part| part == "folders")
        && let Some(id) = path.next().filter(|id| valid_id(id))
    {
        return Ok(id.to_owned());
    }
    bail!(
        "{}",
        lang.text(
            "Drive klasör bağlantısını veya klasör kimliğini gir.",
            "Enter a Drive folder link or folder ID."
        )
    )
}

async fn wait_for_code(listener: TcpListener, state: &str, lang: Language) -> Result<String> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let Ok(Ok(line)) = timeout(Duration::from_secs(2), request_line(&mut stream)).await else {
            continue;
        };
        let mut parts = line.split_ascii_whitespace();
        let (Some("GET"), Some(target)) = (parts.next(), parts.next()) else {
            continue;
        };
        if !target.starts_with("/?") {
            reply(
                &mut stream,
                "404 Not Found",
                lang.text("Sayfa bulunamadı.", "Page not found."),
            )
            .await;
            continue;
        }
        let params: std::collections::HashMap<_, _> =
            url::form_urlencoded::parse(&target.as_bytes()[2..])
                .into_owned()
                .collect();
        if params.get("state").map(String::as_str) != Some(state) {
            reply(
                &mut stream,
                "400 Bad Request",
                lang.text(
                    "Google giriş isteği doğrulanamadı.",
                    "The Google sign-in request could not be verified.",
                ),
            )
            .await;
            continue;
        }
        if let Some(code) = params.get("code").filter(|code| !code.is_empty()) {
            reply(
                &mut stream,
                "200 OK",
                lang.text(
                    "Google izni alındı. Bu sekmeyi kapatıp Drive Player’a dön.",
                    "Google authorization received. Close this tab and return to Drive Player.",
                ),
            )
            .await;
            return Ok(code.clone());
        }
        reply(
            &mut stream,
            "400 Bad Request",
            lang.text(
                "Google giriş izni verilmedi.",
                "Google sign-in was not authorized.",
            ),
        )
        .await;
        bail!(
            "{}",
            lang.text(
                "Google giriş izni verilmedi.",
                "Google sign-in was not authorized."
            )
        );
    }
}

async fn request_line(stream: &mut TcpStream) -> Result<String> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0; 1024];
    while buffer.len() < 8192 {
        let count = stream.read(&mut chunk).await?;
        ensure!(count > 0, "Giriş bağlantısı kapandı.");
        buffer.extend_from_slice(&chunk[..count]);
        if let Some(end) = buffer.windows(2).position(|pair| pair == b"\r\n") {
            return Ok(std::str::from_utf8(&buffer[..end])?.to_owned());
        }
    }
    bail!("Giriş isteği çok uzun.")
}

async fn reply(stream: &mut TcpStream, status: &str, message: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{message}",
        message.len()
    );
    let _ = timeout(
        Duration::from_secs(1),
        stream.write_all(response.as_bytes()),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_upload_scope_errors_request_new_google_consent() {
        assert!(missing_write_scope(&serde_json::json!({"error": {
            "details": [{"reason": "ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]
        }})));
        assert!(!missing_write_scope(&serde_json::json!({"error": {
            "errors": [{"reason": "insufficientFilePermissions"}]
        }})));
        assert!(valid_upload_url(
            &Url::parse("https://www.googleapis.com/upload/drive/v3/files?upload_id=test").unwrap()
        ));
        assert!(!valid_upload_url(
            &Url::parse("https://www.googleapis.com.example.com/upload/drive/v3/files").unwrap()
        ));
    }

    #[test]
    fn upload_preserves_audio_bytes_and_advances_after_google_confirms_each_range() {
        use tokio::io::{AsyncBufReadExt, BufReader};

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut audio = vec![0x42; CHUNK_SIZE];
            audio.extend_from_slice(b"last bytes");
            let size = audio.len() as u64;
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("test.mp3");
            tokio::fs::write(&path, &audio).await.unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let session =
                Url::parse(&format!("http://{}/upload", listener.local_addr().unwrap())).unwrap();
            let server = tokio::spawn(async move {
                for (index, expected) in audio.chunks(CHUNK_SIZE).enumerate() {
                    let (socket, _) = listener.accept().await.unwrap();
                    let mut connection = BufReader::new(socket);
                    let mut headers = String::new();
                    loop {
                        let offset = headers.len();
                        assert!(connection.read_line(&mut headers).await.unwrap() > 0);
                        if &headers[offset..] == "\r\n" {
                            break;
                        }
                    }
                    let start = index * CHUNK_SIZE;
                    let last = start + expected.len() - 1;
                    assert!(
                        headers
                            .to_ascii_lowercase()
                            .contains(&format!("content-range: bytes {start}-{last}/{size}\r\n"))
                    );
                    let mut bytes = vec![0; expected.len()];
                    connection.read_exact(&mut bytes).await.unwrap();
                    assert_eq!(bytes, expected);
                    let response = if index == 0 {
                        format!("HTTP/1.1 308 Resume Incomplete\r\nRange: bytes=0-{last}\r\n")
                    } else {
                        "HTTP/1.1 201 Created\r\n".to_owned()
                    };
                    let socket = connection.get_mut();
                    socket.write_all(response.as_bytes()).await.unwrap();
                    socket
                        .write_all(b"Content-Length: 0\r\nConnection: close\r\n\r\n")
                        .await
                        .unwrap();
                }
            });
            let mut file = tokio::fs::File::open(&path).await.unwrap();
            let client = Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap();
            upload_content(&client, &session, &mut file, size, "audio/mpeg")
                .await
                .unwrap();
            server.await.unwrap();
        });
    }

    #[test]
    fn accepts_drive_folder_links_and_rejects_other_links() {
        let id = "1BoR_-123xyz";
        assert_eq!(folder_id(id, Language::Tr).unwrap(), id);
        assert_eq!(
            folder_id(
                &format!("https://drive.google.com/drive/u/0/folders/{id}?usp=sharing"),
                Language::Tr
            )
            .unwrap(),
            id
        );
        for unsupported in [
            "https://drive.google.com/file/d/1Bob",
            "https://drive.google.com.example.org/drive/folders/1Bob",
            "' in parents",
        ] {
            assert!(folder_id(unsupported, Language::Tr).is_err());
        }
    }

    #[test]
    fn publisher_client_is_detected_without_importing_it() {
        let personal = tempfile::tempdir().unwrap();
        let release = tempfile::tempdir().unwrap();
        let publisher = release.path().join("MixArsivi.Google.json");
        std::fs::write(&publisher, r#"{"installed":{"client_id":"publisher.apps.googleusercontent.com","client_secret":"demo-credential"}}"#).unwrap();
        let config =
            DesktopConfig::configured(Some(personal.path()), Some(release.path()), Language::En)
                .unwrap()
                .unwrap();
        assert_eq!(
            config.credentials().client_id,
            "publisher.apps.googleusercontent.com"
        );
        std::fs::write(personal.path().join("google-oauth.json"), r#"{"installed":{"client_id":"personal.apps.googleusercontent.com","client_secret":"demo-credential"}}"#).unwrap();
        let config =
            DesktopConfig::configured(Some(personal.path()), Some(release.path()), Language::En)
                .unwrap()
                .unwrap();
        assert_eq!(
            config.credentials().client_id,
            "personal.apps.googleusercontent.com"
        );
        assert!(DesktopConfig::read(&publisher, Language::Tr).is_ok());
        assert_eq!(
            folder_url("root").as_deref(),
            Some("https://drive.google.com/drive/my-drive")
        );
        assert!(folder_url("abc/def").is_none());
    }

    #[test]
    fn http_download_streams_the_original_bytes_to_disk() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                request_line(&mut socket).await.unwrap();
                socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n",
                    )
                    .await
                    .unwrap();
                socket.write_all(b"mash").await.unwrap();
                tokio::task::yield_now().await;
                socket.write_all(b"updata").await.unwrap();
            });
            let response = Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(format!("http://{address}/audio"))
                .send()
                .await
                .unwrap();
            let path = tempfile::NamedTempFile::new().unwrap();
            let mut output = tokio::fs::File::from_std(path.reopen().unwrap());
            assert_eq!(
                save_media_response(response, &mut output).await.unwrap(),
                10
            );
            output.flush().await.unwrap();
            assert_eq!(std::fs::read(path.path()).unwrap(), b"mashupdata");
            server.await.unwrap();
        });
    }

    #[test]
    fn loopback_login_ignores_other_requests() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let callback = tokio::spawn(wait_for_code(listener, "test-state", Language::En));
            let http = Client::builder().no_proxy().build().unwrap();
            for (path, status) in [
                ("/favicon.ico", 404),
                ("/?state=wrong&code=no", 400),
                ("/?state=test-state&code=authorized", 200),
            ] {
                let response = http
                    .get(format!("http://{address}{path}"))
                    .send()
                    .await
                    .unwrap();
                assert_eq!(response.status(), status);
            }
            assert_eq!(callback.await.unwrap().unwrap(), "authorized");
        });
    }

    #[test]
    fn cloud_stream_reads_and_seeks_in_buffered_audio() {
        use std::io::{Read, Seek, SeekFrom};
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let bytes: Vec<_> = (0..90_000).map(|position| (position % 251) as u8).collect();
            let body = bytes.clone();
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                request_line(&mut socket).await.unwrap();
                let headers = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: audio/mpeg\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(headers.as_bytes()).await.unwrap();
                socket.write_all(&body).await.unwrap();
            });
            let url = Url::parse(&format!("http://{address}/audio")).unwrap();
            let client = Client::builder().no_proxy().build().unwrap();
            let mut stream = open_audio_stream(client, url, Language::Tr).await.unwrap();
            tokio::task::spawn_blocking(move || {
                let mut sample = [0; 32];
                stream.read_exact(&mut sample).unwrap();
                assert_eq!(sample, bytes[..32]);
                stream.seek(SeekFrom::Start(55_127)).unwrap();
                stream.read_exact(&mut sample).unwrap();
                assert_eq!(sample, bytes[55_127..55_159]);
            }).await.unwrap();
            server.await.unwrap();
        });
    }
}
