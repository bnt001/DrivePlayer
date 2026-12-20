#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod audio;
mod download;
mod drive;
mod icons;
mod interface;
mod language;
mod library;
mod link_import;
mod player;
mod settings_ui;
#[cfg(windows)]
mod taskbar;
mod theme;
#[cfg(windows)]
mod tray;
mod update;
#[cfg(windows)]
mod windows_media;

use anyhow::{Context as _, Result};
use drive::{DesktopConfig, Drive};
use eframe::egui;
use language::Language;
use library::{Folder, FolderScan, OrderScope, Settings, Track, TrackOrder, TrackRef};
use player::{Command, Player, Snapshot};
use settings_ui::Section;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use theme::Theme;
use tokio::runtime::{Builder, Handle};

const APP_NAME: &str = "Drive Player";

fn main() -> eframe::Result<()> {
    let runtime = Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("İşlem kuyruğu başlatılamadı.");
    let handle = runtime.handle().clone();
    let icon = Arc::new(
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/drive-player.png"))
            .expect("Uygulama simgesi okunamadı."),
    );
    let result = eframe::run_native(
        APP_NAME,
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([940.0, 660.0])
                .with_min_inner_size([660.0, 470.0])
                .with_icon(icon.clone()),
            vsync: true,
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(MixApp::new(cc, handle, &icon)?))),
    );
    runtime.shutdown_background();
    result
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
enum View {
    #[default]
    Home,
    All,
    Favorites,
    Queue,
    Settings,
    Folder(Folder),
    Subfolder {
        source: Arc<Folder>,
        folder: Arc<Folder>,
        name: String,
    },
}

impl View {
    fn source(&self) -> Option<&Folder> {
        match self {
            Self::Folder(folder) => Some(folder),
            Self::Subfolder { source, .. } => Some(source),
            _ => None,
        }
    }

    fn directory(&self) -> Option<&Folder> {
        match self {
            Self::Subfolder { folder, .. } => Some(folder),
            _ => self.source(),
        }
    }

    fn includes(&self, track: &Track) -> bool {
        match self {
            Self::Subfolder { folder, .. } => *folder == track.parent,
            _ => true,
        }
    }

    fn order_scope(&self) -> Option<OrderScope> {
        match self {
            Self::All => Some(OrderScope::All),
            Self::Favorites => Some(OrderScope::Favorites),
            _ => self.directory().cloned().map(OrderScope::Folder),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Popup {
    #[default]
    None,
    Sources,
    ImportLink,
}

struct TrackView {
    view: View,
    query: String,
    tracks: Arc<[TrackRef]>,
}

#[derive(Default)]
struct IndexedFolder {
    name: String,
    tracks: Arc<[TrackRef]>,
    request: Option<u64>,
}

enum Event {
    Folder(Folder, u64, Result<FolderScan>),
    Login {
        write: bool,
        result: Result<bool>,
    },
    Logout(Result<()>),
    Download(download::Event),
    Upload(UploadRequest, Result<drive::UploadResult>),
    ImportLink(Folder, Result<ImportedAudio>),
    UpdateCheck(Result<Option<update::Release>>),
    ScheduledUpdateCheck(u64),
    #[cfg(windows)]
    UpdateDownload(Result<tempfile::TempPath>),
}

struct UploadRequest {
    folder: String,
    paths: Vec<PathBuf>,
    _temporary: Option<tempfile::TempDir>,
}

#[derive(Clone, PartialEq, Eq)]
struct ImportTarget {
    source: Folder,
    directory: Folder,
    name: String,
}

enum ImportInput {
    Link(url::Url),
    File(PathBuf),
}

enum ImportedAudio {
    Local(PathBuf),
    Drive(UploadRequest),
}

struct MixApp {
    runtime: Handle,
    context: egui::Context,
    sender: mpsc::Sender<Event>,
    receiver: mpsc::Receiver<Event>,
    download_queue: tokio::sync::mpsc::UnboundedSender<download::Request>,
    pending_downloads: HashMap<PathBuf, HashSet<String>>,
    default_download_directory: Option<PathBuf>,
    data: Option<PathBuf>,
    settings: Settings,
    theme: Theme,
    logo: egui::TextureHandle,
    settings_section: Section,
    update_repository: String,
    update_status: update::Status,
    update_error: Option<String>,
    update_timer: Option<tokio::task::JoinHandle<()>>,
    update_schedule: u64,
    #[cfg(windows)]
    update_key_input: String,
    save_at: Option<Instant>,
    drive: Option<Arc<Drive>>,
    folder_input: String,
    indexes: HashMap<Folder, IndexedFolder>,
    scan_slots: Arc<tokio::sync::Semaphore>,
    next_scan: u64,
    auth_busy: bool,
    upload_busy: bool,
    upload_permission: Option<UploadRequest>,
    link_targets: Vec<ImportTarget>,
    link_target: usize,
    link_input: String,
    link_focus: bool,
    link_busy: bool,
    connected: bool,
    popup: Popup,
    view: View,
    view_before_queue: View,
    query: String,
    track_view: Option<TrackView>,
    scroll_to_track: Option<String>,
    status: Option<(String, bool)>,
    player: Player,
    seek_value: Option<f32>,
    #[cfg(windows)]
    main_window: Option<usize>,
    #[cfg(windows)]
    taskbar: Option<taskbar::Preview>,
    #[cfg(windows)]
    window_title: String,
    #[cfg(windows)]
    tray: Option<tray::Tray>,
}

impl MixApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        runtime: Handle,
        icon: &egui::IconData,
    ) -> Result<Self> {
        let context = &cc.egui_ctx;
        theme::load_fonts(context);
        let logo = context.load_texture(
            APP_NAME,
            egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            ),
            egui::TextureOptions::LINEAR,
        );
        let (sender, receiver) = mpsc::channel();
        let mut status = None;
        let data = match library::data_directory() {
            Ok(path) => Some(path),
            Err(error) => {
                status = Some((format!("Ayar klasörü açılamadı. {error}"), true));
                None
            }
        };
        let mut settings = Settings::default();
        if let Some(data) = &data {
            match Settings::load(&data.join("ayarlar.json")) {
                Ok(saved) => settings = saved,
                Err(error) => status = Some((format!("Kayıtlı ayarlar okunamadı. {error}"), true)),
            }
        }
        let lang = settings.language;
        let update_repository = update::BUILTIN_REPOSITORY
            .unwrap_or(&settings.update_repository)
            .to_owned();
        let theme = Theme::from(settings.appearance.colors());
        theme.style(context);
        let drive = match configured_drive(data.as_deref(), lang) {
            Ok(drive) => drive,
            Err(error) => {
                status = Some((
                    format!(
                        "{} {error:#}",
                        lang.text(
                            "Google ayarı okunamadı.",
                            "Google configuration could not be read."
                        )
                    ),
                    true,
                ));
                None
            }
        };
        let connected = drive.as_ref().is_some_and(|drive| drive.has_saved_login());
        #[cfg(windows)]
        let window = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            cc.window_handle()
                .ok()
                .and_then(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as usize),
                    _ => None,
                })
        };
        #[cfg(not(windows))]
        let window = None;
        let player = Player::new(
            runtime.clone(),
            context.clone(),
            settings.playback,
            settings.volume,
            drive.clone(),
            lang,
            window,
        )
        .context(lang.text(
            "Ses işlemleri başlatılamadı.",
            "The audio worker could not be started.",
        ))?;
        #[cfg(windows)]
        let taskbar = window.and_then(|window| {
            taskbar::Preview::attach(window, context.clone(), player.command_handler()).ok()
        });
        let download_sender = sender.clone();
        let download_context = context.clone();
        let download_queue = download::start(&runtime, move |event| {
            let _ = download_sender.send(Event::Download(event));
            download_context.request_repaint();
        });
        let mut app = Self {
            runtime,
            context: context.clone(),
            sender,
            receiver,
            download_queue,
            pending_downloads: HashMap::new(),
            default_download_directory: download::default_directory(),
            data,
            settings,
            theme,
            logo,
            settings_section: Section::Appearance,
            update_repository,
            update_status: update::Status::Idle,
            update_error: None,
            update_timer: None,
            update_schedule: 0,
            #[cfg(windows)]
            update_key_input: String::new(),
            drive,
            status,
            connected,
            player,
            save_at: None,
            folder_input: String::new(),
            indexes: HashMap::new(),
            scan_slots: Arc::new(tokio::sync::Semaphore::new(2)),
            next_scan: 0,
            auth_busy: false,
            upload_busy: false,
            upload_permission: None,
            link_targets: Vec::new(),
            link_target: 0,
            link_input: String::new(),
            link_focus: false,
            link_busy: false,
            popup: Popup::None,
            view: View::Home,
            view_before_queue: View::Home,
            query: String::new(),
            track_view: None,
            scroll_to_track: None,
            seek_value: None,
            #[cfg(windows)]
            main_window: window,
            #[cfg(windows)]
            taskbar,
            #[cfg(windows)]
            window_title: APP_NAME.into(),
            #[cfg(windows)]
            tray: None,
        };
        for path in std::env::args_os()
            .skip(1)
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
        {
            let absolute = std::path::absolute(&path).unwrap_or(path);
            let folder = Folder::Local(absolute);
            if !app.settings.folders.contains(&folder) {
                app.settings.folders.push(folder);
            }
        }
        app.refresh();
        if app.settings.update_interval.duration().is_some() && !app.update_repository.is_empty() {
            app.check_for_update();
        }
        #[cfg(windows)]
        if let Some(data) = &app.data {
            let cache = data.join("updates");
            app.runtime
                .spawn_blocking(move || update::clean_downloads(&cache));
        }
        Ok(app)
    }

    fn lang(&self) -> Language {
        self.settings.language
    }

    fn set_language(&mut self, language: Language) {
        self.settings.language = language;
        self.status = None;
        self.player.send(Command::Language(language));
        #[cfg(windows)]
        {
            self.tray = None;
        }
        self.save();
    }

    fn download_directory(&self) -> Option<&Path> {
        self.settings
            .download_directory
            .as_deref()
            .or(self.default_download_directory.as_deref())
    }

    fn choose_download_directory(&mut self) {
        let lang = self.lang();
        let mut dialog = rfd::FileDialog::new()
            .set_title(lang.text("İndirme konumunu seç", "Select download location"));
        if let Some(path) = self.download_directory() {
            dialog = dialog.set_directory(path);
        }
        if let Some(path) = dialog.pick_folder() {
            self.settings.download_directory = Some(path);
            self.save();
        }
    }

    fn is_downloaded(&self, base: &Path, key: &str) -> bool {
        self.settings
            .downloads
            .get(base)
            .and_then(|files| files.get(key))
            .is_some_and(|file| file.exists_in(base))
    }

    fn download_tracks(&mut self, tracks: impl IntoIterator<Item = TrackRef>) {
        let lang = self.lang();
        let Some(base) = self.download_directory().map(Path::to_owned) else {
            self.select_view(View::Settings);
            self.settings_section = Section::Downloads;
            self.notice(lang.text(
                "Önce bir indirme konumu seç.",
                "Select a download location first.",
            ));
            return;
        };
        let mut keys = HashSet::new();
        let tracks: Vec<_> = tracks
            .into_iter()
            .filter(|track| {
                let key = track.key();
                if self.is_downloaded(&base, &key)
                    || self
                        .pending_downloads
                        .get(&base)
                        .is_some_and(|pending| pending.contains(&key))
                {
                    return false;
                }
                keys.insert(key)
            })
            .collect();
        if tracks.is_empty() {
            self.notice(lang.text(
                "Bu parçalar zaten indirildi veya sırada.",
                "These tracks are already downloaded or queued.",
            ));
            return;
        }
        let count = tracks.len();
        let drive = self.drive.clone().filter(|_| self.connected);
        if self
            .download_queue
            .send(download::Request {
                base: base.clone(),
                tracks,
                drive,
                language: lang,
            })
            .is_err()
        {
            self.error(lang.text(
                "İndirme kuyruğuna erişilemiyor.",
                "The download queue is unavailable.",
            ));
            return;
        }
        self.pending_downloads.entry(base).or_default().extend(keys);
        self.notice(format!(
            "{} · {}",
            lang.text("İndirme sırasında", "Queued for download"),
            lang.tracks(count)
        ));
    }

    fn open_drive_folder(&mut self, id: &str) {
        let result = drive::folder_url(id).and_then(|url| open::that_detached(url).ok());
        if result.is_none() {
            self.error(self.lang().text(
                "Drive klasörü tarayıcıda açılamadı.",
                "The Drive folder could not be opened in the browser.",
            ));
        }
    }

    fn post(&self) -> impl FnOnce(Event) + Send + 'static + use<> {
        let sender = self.sender.clone();
        let context = self.context.clone();
        move |event| {
            let _ = sender.send(event);
            context.request_repaint();
        }
    }

    fn notice(&mut self, message: impl Into<String>) {
        self.status = Some((message.into(), false));
    }

    fn error(&mut self, message: impl Into<String>) {
        self.status = Some((message.into(), true));
    }

    fn save(&mut self) {
        self.save_at = None;
        if let Some(data) = &self.data
            && let Err(error) = library::save_json(&data.join("ayarlar.json"), &self.settings)
        {
            self.error(format!(
                "{} {error}",
                self.lang()
                    .text("Ayarlar kaydedilemedi.", "Settings could not be saved.")
            ));
        }
    }

    fn select_view(&mut self, view: View) {
        if self.view != view {
            if view == View::Queue {
                self.view_before_queue = self.view.clone();
            }
            self.view = view;
            self.query.clear();
            self.track_view = None;
            self.scroll_to_track = None;
        }
    }

    fn open_track_folder(&mut self, track: &Track, show_track: bool) {
        let key = track.key();
        let missing = show_track
            && !self
                .indexes
                .get(track.source.as_ref())
                .is_some_and(|entry| entry.tracks.iter().any(|item| item.key() == key));
        let view = if missing {
            View::Queue
        } else if track.parent == track.source {
            View::Folder((*track.source).clone())
        } else {
            View::Subfolder {
                source: track.source.clone(),
                folder: track.parent.clone(),
                name: track.folder.to_string(),
            }
        };
        self.select_view(view);
        self.query.clear();
        if show_track {
            self.scroll_to_track = Some(key);
        }
    }

    fn add_local(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .set_title(
                self.lang()
                    .text("Müzik klasörlerini seç", "Select music folders"),
            )
            .pick_folders()
        {
            for path in paths {
                self.add_folder(Folder::Local(path));
            }
            self.select_view(View::Home);
            self.popup = Popup::None;
        }
    }

    fn add_drive(&mut self) {
        match drive::folder_id(&self.folder_input, self.lang()) {
            Ok(id) => {
                self.add_folder(Folder::Drive(id));
                self.select_view(View::Home);
                self.folder_input.clear();
            }
            Err(error) => self.error(error.to_string()),
        }
    }

    fn add_folder(&mut self, folder: Folder) {
        if self.settings.folders.contains(&folder) {
            self.notice(
                self.lang()
                    .text("Bu klasör zaten ekli.", "This folder is already added."),
            );
            return;
        }
        self.settings.folders.push(folder.clone());
        self.scan_folder(folder);
        self.track_view = None;
        self.save();
    }

    fn remove_folder(&mut self, folder: &Folder) {
        self.settings.folders.retain(|item| item != folder);
        if let Folder::Drive(id) = folder {
            self.settings.drive_names.remove(id);
        }
        self.indexes.remove(folder);
        self.track_view = None;
        self.save();
    }

    fn folder_name(&self, folder: &Folder) -> String {
        self.indexes
            .get(folder)
            .filter(|entry| !entry.name.is_empty())
            .map(|entry| entry.name.clone())
            .or_else(|| match folder {
                Folder::Drive(id) => self.settings.drive_names.get(id).cloned(),
                Folder::Local(_) => None,
            })
            .unwrap_or_else(|| folder.fallback_name(self.lang()))
    }

    fn scan_folder(&mut self, folder: Folder) {
        let drive = match &folder {
            Folder::Drive(_) if self.connected => self.drive.clone(),
            Folder::Drive(_) => return,
            Folder::Local(_) => None,
        };
        let index = self.indexes.entry(folder.clone()).or_default();
        if index.request.is_some() {
            return;
        }
        self.next_scan = self.next_scan.wrapping_add(1);
        let request = self.next_scan;
        index.request = Some(request);
        let post = self.post();
        let lang = self.lang();
        let scan_slots = self.scan_slots.clone();
        self.runtime.spawn(async move {
            let Ok(_permit) = scan_slots.acquire_owned().await else {
                return;
            };
            let result = match &folder {
                Folder::Local(path) => {
                    let path = path.clone();
                    tokio::task::spawn_blocking(move || library::scan_local(&path, lang))
                        .await
                        .unwrap_or_else(|error| Err(error.into()))
                }
                Folder::Drive(id) => match drive {
                    Some(drive) => drive.scan(id, lang).await,
                    None => Err(anyhow::anyhow!(
                        "{}",
                        lang.text("Google Drive’a giriş yap.", "Sign in to Google Drive.")
                    )),
                },
            };
            post(Event::Folder(folder, request, result));
        });
    }

    fn refresh(&mut self) {
        if let Some(folder) = self.view.source() {
            self.scan_folder(folder.clone());
        } else {
            for folder in self.settings.folders.clone() {
                self.scan_folder(folder);
            }
        }
    }

    fn scan_drive_folders(&mut self) {
        for folder in self.settings.folders.clone() {
            if matches!(&folder, Folder::Drive(_)) {
                self.scan_folder(folder);
            }
        }
    }

    fn choose_upload_files(&mut self, folder: String) {
        let lang = self.lang();
        let Some(paths) = rfd::FileDialog::new()
            .set_title(lang.text("Drive’a yüklenecek parçalar", "Tracks to upload to Drive"))
            .add_filter(
                lang.text("Ses dosyaları", "Audio files"),
                &library::AUDIO_FORMATS,
            )
            .pick_files()
        else {
            return;
        };
        self.start_upload(UploadRequest {
            folder,
            paths,
            _temporary: None,
        });
    }

    fn open_link_import(&mut self) {
        self.link_targets.clear();
        if let View::Subfolder {
            source,
            folder,
            name,
        } = &self.view
        {
            self.link_targets.push(ImportTarget {
                source: source.as_ref().clone(),
                directory: folder.as_ref().clone(),
                name: name.clone(),
            });
        }
        for folder in &self.settings.folders {
            let name = self.folder_name(folder);
            self.link_targets.push(ImportTarget {
                source: folder.clone(),
                directory: folder.clone(),
                name,
            });
        }
        self.link_target = self
            .view
            .directory()
            .and_then(|folder| {
                self.link_targets
                    .iter()
                    .position(|target| &target.directory == folder)
            })
            .unwrap_or(0);
        self.link_input.clear();
        self.link_focus = true;
        self.popup = Popup::ImportLink;
    }

    fn choose_link_import_file(&mut self) {
        let lang = self.lang();
        if let Some(path) = rfd::FileDialog::new()
            .set_title(lang.text("Ses dosyası seç", "Choose an audio file"))
            .add_filter(
                lang.text("Ses dosyaları", "Audio files"),
                &library::AUDIO_FORMATS,
            )
            .pick_file()
        {
            self.start_link_import(ImportInput::File(path));
        }
    }

    fn start_link_import(&mut self, input: ImportInput) {
        let Some(target) = self.link_targets.get(self.link_target).cloned() else {
            return;
        };
        if self.link_busy
            || self.upload_busy
            || self.auth_busy
            || self.upload_permission.is_some()
            || (matches!(target.directory, Folder::Drive(_)) && !self.connected)
        {
            return;
        }
        self.link_busy = true;
        self.link_input.clear();
        self.popup = Popup::None;
        let lang = self.lang();
        self.notice(match &input {
            ImportInput::Link(_) => lang.text("Ses dosyası indiriliyor…", "Downloading audio…"),
            ImportInput::File(_) => lang.text("Ses dosyası ekleniyor…", "Importing audio…"),
        });
        let post = self.post();
        self.runtime.spawn(async move {
            post(Event::ImportLink(
                target.source,
                import_audio(input, target.directory, lang).await,
            ));
        });
    }

    fn start_upload(&mut self, request: UploadRequest) {
        let Some(drive) = self.drive.clone().filter(|_| self.connected) else {
            return;
        };
        if self.upload_busy || self.auth_busy || self.link_busy {
            return;
        }
        self.upload_busy = true;
        let lang = self.lang();
        self.notice(lang.text(
            "Parçalar Google Drive’a yükleniyor…",
            "Uploading tracks to Google Drive…",
        ));
        let post = self.post();
        self.runtime.spawn(async move {
            let result = drive.upload(&request.folder, &request.paths, lang).await;
            post(Event::Upload(request, result));
        });
    }

    fn clear_drive_indexes(&mut self) {
        self.indexes
            .retain(|folder, _| matches!(folder, Folder::Local(_)));
        self.track_view = None;
    }

    fn import_oauth(&mut self) {
        if self.auth_busy || self.upload_busy || self.link_busy {
            return;
        }
        let lang = self.lang();
        let path = rfd::FileDialog::new()
            .add_filter("Google OAuth", &["json"])
            .set_title(lang.text("Google Masaüstü OAuth dosyası", "Google Desktop OAuth file"))
            .pick_file();
        let Some(path) = path else { return };
        let result = (|| -> Result<Arc<Drive>> {
            let config = DesktopConfig::read(&path, lang)?;
            let drive = Drive::new(config.credentials())?;
            let data = self.data.as_ref().context(lang.text(
                "Ayar klasörüne erişilemiyor.",
                "The settings folder is unavailable.",
            ))?;
            library::save_json(&data.join("google-oauth.json"), &config)?;
            Ok(Arc::new(drive))
        })();
        match result {
            Ok(drive) => {
                self.upload_permission = None;
                self.clear_drive_indexes();
                self.connected = drive.has_saved_login();
                self.player.send(Command::Drive(Some(drive.clone())));
                self.drive = Some(drive);
                self.notice(lang.text(
                    "Google giriş ayarı yüklendi.",
                    "Google sign-in configuration loaded.",
                ));
                self.scan_drive_folders();
            }
            Err(error) => self.error(format!("{error:#}")),
        }
    }

    fn sign_in(&mut self) {
        self.sign_in_with_access(false);
    }

    fn sign_in_with_access(&mut self, write: bool) {
        if self.auth_busy || self.upload_busy || self.link_busy {
            return;
        }
        let lang = self.lang();
        if self.drive.is_none() {
            match configured_drive(self.data.as_deref(), lang) {
                Ok(drive) => self.drive = drive,
                Err(error) => {
                    self.error(format!("{error:#}"));
                    return;
                }
            }
        }
        let Some(drive) = self.drive.clone() else {
            self.error(lang.text(
                "Bu pakette Google giriş ayarı yok. Yayıncıdan yapılandırılmış paketi alabilir veya gelişmiş ayarlardan kendi dosyanı seçebilirsin.",
                "Google sign-in is not configured in this package. Get a configured package from the publisher or select your own file in Advanced.",
            ));
            return;
        };
        self.auth_busy = true;
        self.notice(lang.text(
            "Tarayıcıda Google girişini tamamla.",
            "Complete Google sign-in in your browser.",
        ));
        let post = self.post();
        self.runtime.spawn(async move {
            post(Event::Login {
                write,
                result: drive.sign_in(write, lang).await,
            });
        });
    }

    fn sign_out(&mut self) {
        if self.auth_busy || self.upload_busy || self.link_busy {
            return;
        }
        let Some(drive) = self.drive.clone() else {
            return;
        };
        let lang = self.lang();
        self.auth_busy = true;
        self.upload_permission = None;
        let post = self.post();
        self.runtime.spawn(async move {
            post(Event::Logout(drive.sign_out(lang).await));
        });
    }

    fn receive(&mut self) {
        while let Ok(event) = self.receiver.try_recv() {
            let lang = self.lang();
            match event {
                Event::UpdateCheck(result) => {
                    match result {
                        Ok(Some(release)) => {
                            self.update_status = update::Status::Available(release)
                        }
                        Ok(None) => self.update_status = update::Status::Current,
                        Err(error) => {
                            self.update_status = update::Status::Idle;
                            self.update_error = Some(format!("{error:#}"));
                        }
                    }
                    self.schedule_update_check();
                }
                Event::ScheduledUpdateCheck(schedule) if schedule == self.update_schedule => {
                    self.check_for_update();
                }
                Event::ScheduledUpdateCheck(_) => {}
                #[cfg(windows)]
                Event::UpdateDownload(result) => self.finish_update(result),
                Event::Folder(folder, request, result) => {
                    let Some(index) = self
                        .indexes
                        .get_mut(&folder)
                        .filter(|index| index.request == Some(request))
                    else {
                        continue;
                    };
                    index.request = None;
                    match result {
                        Ok(scan) => {
                            index.name = scan.name;
                            index.tracks = scan.tracks.into();
                            self.track_view = None;
                            if let Folder::Drive(id) = folder
                                && self.settings.drive_names.get(&id) != Some(&index.name)
                            {
                                self.settings.drive_names.insert(id, index.name.clone());
                                self.save();
                            }
                            if scan.skipped > 0 {
                                self.notice(format!(
                                    "{} · {}",
                                    lang.text(
                                        "Okunamayan dosya veya klasör",
                                        "Files or folders that could not be read"
                                    ),
                                    scan.skipped
                                ));
                            }
                        }
                        Err(error) => self.error(format!(
                            "{} {error:#}",
                            lang.text("Klasör okunamadı.", "The folder could not be read.")
                        )),
                    }
                }
                Event::Login { write, result } => {
                    self.auth_busy = false;
                    match result {
                        Ok(saved) => {
                            self.connected = true;
                            if !write {
                                self.upload_permission = None;
                                self.clear_drive_indexes();
                                self.player.send(Command::Drive(self.drive.clone()));
                                self.scan_drive_folders();
                            }
                            self.notice(if saved { lang.text("Google Drive’a bağlandın.", "Connected to Google Drive.") }
                                else { lang.text("Google Drive’a bağlandın. Oturum yalnızca uygulama açıkken geçerli.",
                                                "Connected to Google Drive. This session lasts until you close the app.") });
                            if write && let Some(request) = self.upload_permission.take() {
                                self.start_upload(request);
                            } else if !self.folder_input.trim().is_empty() {
                                self.add_drive();
                            }
                        }
                        Err(error) => self.error(format!("{error:#}")),
                    }
                }
                Event::Logout(result) => {
                    self.auth_busy = false;
                    match result {
                        Ok(()) => {
                            self.connected = false;
                            self.clear_drive_indexes();
                            self.player.send(Command::Drive(None));
                            self.notice(lang.text(
                                "Google oturumu bu bilgisayardan kaldırıldı.",
                                "The Google session was removed from this computer.",
                            ));
                        }
                        Err(error) => self.error(format!("{error:#}")),
                    }
                }
                Event::Upload(request, result) => {
                    self.upload_busy = false;
                    match result {
                        Ok(drive::UploadResult::NeedsPermission) => {
                            self.upload_permission = Some(request);
                            self.notice(lang.text(
                                "Parça yüklemek için Google Drive yazma izni gerekiyor.",
                                "Google Drive write access is needed to upload tracks.",
                            ));
                        }
                        Ok(drive::UploadResult::Finished { uploaded, errors }) => {
                            if uploaded > 0 {
                                for (folder, index) in &mut self.indexes {
                                    if matches!(folder, Folder::Drive(_)) {
                                        index.request = None;
                                    }
                                }
                                self.scan_drive_folders();
                            }
                            if errors.is_empty() {
                                self.notice(format!(
                                    "{} · {}",
                                    lang.text("Drive’a yüklendi", "Uploaded to Drive"),
                                    lang.tracks(uploaded)
                                ));
                            } else {
                                self.error(format!(
                                    "{} {uploaded} · {} {} · {}",
                                    lang.text("Yüklenen", "Uploaded"),
                                    lang.text("Başarısız", "Failed"),
                                    errors.len(),
                                    errors.join(" · ")
                                ));
                            }
                        }
                        Err(error) => self.error(format!("{error:#}")),
                    }
                }
                Event::ImportLink(source, result) => {
                    self.link_busy = false;
                    match result {
                        Ok(ImportedAudio::Drive(request)) => self.start_upload(request),
                        Ok(ImportedAudio::Local(path)) => {
                            if self.settings.folders.contains(&source) {
                                if let Some(index) = self.indexes.get_mut(&source) {
                                    index.request = None;
                                }
                                self.scan_folder(source);
                            }
                            let name = path
                                .file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy();
                            self.notice(format!(
                                "{} · {name}",
                                lang.text("Parça klasöre eklendi", "Track added to the folder")
                            ));
                        }
                        Err(error) => self.error(format!("{error:#}")),
                    }
                }
                Event::Download(download::Event::Track { base, key, result }) => {
                    if let Some(pending) = self.pending_downloads.get_mut(&base) {
                        pending.remove(&key);
                        if pending.is_empty() {
                            self.pending_downloads.remove(&base);
                        }
                    }
                    if let Ok(file) = result {
                        self.settings
                            .downloads
                            .entry(base)
                            .or_default()
                            .insert(key, file);
                        self.save_at = Some(Instant::now() + Duration::from_millis(250));
                    }
                }
                Event::Download(download::Event::Batch {
                    completed,
                    failed,
                    error,
                }) => {
                    if let Some(error) = error {
                        self.error(format!(
                            "{} {completed} · {} {failed} · {error}",
                            lang.text("İndirilen", "Downloaded"),
                            lang.text("Başarısız", "Failed")
                        ));
                    } else {
                        self.notice(format!(
                            "{} · {}",
                            lang.text("İndirme tamamlandı", "Download complete"),
                            lang.tracks(completed)
                        ));
                    }
                    if self.save_at.is_some() {
                        self.save();
                    }
                }
            }
        }
    }

    fn favorite(&mut self, track: &Track) {
        let key = track.key();
        if !self.settings.favorites.remove(&key) {
            self.settings.favorites.insert(key);
        }
        if self.view == View::Favorites {
            self.track_view = None;
        }
        self.save();
    }

    fn visible_tracks(&mut self, playback: &Snapshot) -> Arc<[TrackRef]> {
        if self.view == View::Queue {
            return playback.queue.clone();
        }
        let query = self.query.trim();
        let saved_order = self.view.order_scope().and_then(|scope| {
            self.settings
                .track_orders
                .iter()
                .find(|order| order.scope == scope)
        });
        if let View::Folder(folder @ Folder::Local(_)) = &self.view
            && query.is_empty()
            && saved_order.is_none()
        {
            return self
                .indexes
                .get(folder)
                .map(|index| index.tracks.clone())
                .unwrap_or_default();
        }
        if let Some(view) = &self.track_view
            && view.view == self.view
            && view.query == query
        {
            return view.tracks.clone();
        }
        let needle = library::search_key(query);
        let mut seen = HashSet::new();
        let indexes = match self.view.source() {
            Some(folder) => self.indexes.get(folder).into_iter().collect::<Vec<_>>(),
            None => self
                .settings
                .folders
                .iter()
                .filter_map(|folder| self.indexes.get(folder))
                .collect(),
        };
        let mut tracks: Vec<_> = indexes
            .into_iter()
            .flat_map(|folder| folder.tracks.iter())
            .filter(|track| {
                self.view.includes(track)
                    && (needle.is_empty()
                        || library::search_key(&track.name).contains(&needle)
                        || library::search_key(&track.folder).contains(&needle))
            })
            .filter(|track| {
                let key = track.key();
                (self.view != View::Favorites || self.settings.favorites.contains(&key))
                    && seen.insert(key)
            })
            .cloned()
            .collect();
        if self.view.source().is_none() {
            library::sort_tracks(&mut tracks);
        }
        if let Some(order) = saved_order {
            library::apply_track_order(&mut tracks, &order.keys);
        }
        let tracks: Arc<[TrackRef]> = tracks.into();
        self.track_view = Some(TrackView {
            view: self.view.clone(),
            query: query.to_owned(),
            tracks: tracks.clone(),
        });
        tracks
    }

    fn move_library_track(&mut self, tracks: &[TrackRef], from: usize, to: usize) {
        let Some(scope) = self.view.order_scope() else {
            return;
        };
        let mut keys: Vec<_> = tracks.iter().map(|track| track.key()).collect();
        library::move_item(&mut keys, from, to);
        if let Some(order) = self
            .settings
            .track_orders
            .iter_mut()
            .find(|order| order.scope == scope)
        {
            let visible: HashSet<_> = keys.iter().cloned().collect();
            keys.extend(
                order
                    .keys
                    .iter()
                    .filter(|key| !visible.contains(*key))
                    .cloned(),
            );
            order.keys = keys;
        } else {
            self.settings.track_orders.push(TrackOrder { scope, keys });
        }
        self.track_view = None;
        self.schedule_save();
    }

    fn reset_library_order(&mut self) {
        if let Some(scope) = self.view.order_scope() {
            self.settings
                .track_orders
                .retain(|order| order.scope != scope);
            self.track_view = None;
            self.schedule_save();
        }
    }

    fn update_volume(&mut self, volume: f32) {
        self.settings.volume = volume.clamp(0.0, 1.0);
        self.player.send(Command::Volume(self.settings.volume));
        self.schedule_save();
    }

    fn schedule_save(&mut self) {
        self.save_at = Some(Instant::now() + Duration::from_millis(300));
    }

    fn update_playback_options(&mut self) {
        self.player.send(Command::Options(self.settings.playback));
        self.save();
    }

    fn toggle_play(&mut self, playback: &Snapshot) {
        if playback.current.is_some() {
            self.player.send(Command::PlayPause);
        } else {
            let tracks = self.visible_tracks(playback);
            if !tracks.is_empty() {
                self.player.send(Command::Start(tracks, None));
            }
        }
    }

    fn schedule_update_check(&mut self) {
        if let Some(timer) = self.update_timer.take() {
            timer.abort();
        }
        self.update_schedule = self.update_schedule.wrapping_add(1);
        let Some(delay) = self.settings.update_interval.duration() else {
            return;
        };
        if update::Repository::parse(&self.update_repository).is_none() {
            return;
        }
        let schedule = self.update_schedule;
        let post = self.post();
        self.update_timer = Some(self.runtime.spawn(async move {
            tokio::time::sleep(delay).await;
            post(Event::ScheduledUpdateCheck(schedule));
        }));
    }

    fn check_for_update(&mut self) {
        if self.update_status.busy() {
            self.schedule_update_check();
            return;
        }
        let lang = self.lang();
        let Some(repository) = update::Repository::parse(&self.update_repository) else {
            self.update_error = Some(
                lang.text(
                    "GitHub deposunu kullanıcı/depo biçiminde ya da GitHub bağlantısı olarak gir.",
                    "Enter the GitHub repository as owner/repo or paste its GitHub link.",
                )
                .into(),
            );
            return;
        };
        self.update_repository = repository.name().to_owned();
        if let Some(timer) = self.update_timer.take() {
            timer.abort();
        }
        self.update_schedule = self.update_schedule.wrapping_add(1);
        if update::BUILTIN_REPOSITORY.is_none()
            && self.settings.update_repository != self.update_repository
        {
            self.settings
                .update_repository
                .clone_from(&self.update_repository);
            self.save();
        }
        self.update_status = update::Status::Checking;
        self.update_error = None;
        let post = self.post();
        self.runtime.spawn(async move {
            post(Event::UpdateCheck(update::check(repository, lang).await));
        });
    }

    #[cfg(windows)]
    fn install_update(&mut self, release: update::Release) {
        let lang = self.lang();
        let Some(data) = &self.data else {
            self.update_error = Some(
                lang.text(
                    "Güncelleme klasörü açılamadı.",
                    "The update folder could not be opened.",
                )
                .into(),
            );
            return;
        };
        let cache = data.join("updates");
        let progress = Arc::new(std::sync::atomic::AtomicU64::new(0));
        self.update_status = update::Status::Downloading(release.clone(), progress.clone());
        self.update_error = None;
        let post = self.post();
        self.runtime.spawn(async move {
            post(Event::UpdateDownload(
                update::download(release, cache, progress, lang).await,
            ));
        });
    }

    #[cfg(windows)]
    fn finish_update(&mut self, result: Result<tempfile::TempPath>) {
        let update::Status::Downloading(release, _) = std::mem::take(&mut self.update_status)
        else {
            return;
        };
        self.save();
        match result.and_then(update::install) {
            Ok(()) => {
                self.update_status = update::Status::Installing;
                self.context.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(error) => {
                self.update_status = update::Status::Available(release);
                self.update_error = Some(format!(
                    "{} {error:#}",
                    self.lang().text(
                        "Güncelleme yüklenemedi.",
                        "The update could not be installed."
                    )
                ));
            }
        }
    }

    #[cfg(windows)]
    fn update_taskbar(&mut self, context: &egui::Context, snapshot: &Snapshot) {
        let title = if snapshot.has_audio || snapshot.loading {
            snapshot
                .track()
                .map(|track| track.title())
                .filter(|title| !title.trim().is_empty())
                .unwrap_or(APP_NAME)
        } else {
            APP_NAME
        };
        if self.window_title != title {
            self.window_title.clear();
            self.window_title.push_str(title);
            context.send_viewport_cmd(egui::ViewportCommand::Title(self.window_title.clone()));
        }
        let lang = self.lang();
        if let Some(taskbar) = &mut self.taskbar {
            taskbar.sync(snapshot, lang);
        }
    }

    #[cfg(windows)]
    fn hide_on_close(&mut self, context: &egui::Context) -> bool {
        if matches!(self.update_status, update::Status::Installing) {
            return false;
        }
        if !self.settings.close_to_tray {
            self.tray = None;
            return false;
        }
        if context.input(|input| input.viewport().close_requested()) {
            if self.tray.as_ref().is_some_and(tray::Tray::exiting) {
                return false;
            }
            if self.tray.is_none() {
                let result = self
                    .main_window
                    .context(self.lang().text(
                        "Windows penceresi bulunamadı.",
                        "The Windows app window was not found.",
                    ))
                    .and_then(|window| tray::Tray::start(window, self.lang()).map_err(Into::into));
                match result {
                    Ok(tray) => self.tray = Some(tray),
                    Err(error) => {
                        context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                        self.settings.close_to_tray = false;
                        self.save();
                        self.error(format!(
                            "{} {error}",
                            self.lang().text(
                                "Sistem tepsisi açılamadı.",
                                "The system tray could not be opened."
                            )
                        ));
                        return false;
                    }
                }
            }
            if let Some(tray) = &self.tray
                && tray.can_hide()
            {
                context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                tray.hide();
                self.track_view = None;
                return true;
            }
        }
        self.tray.as_ref().is_some_and(tray::Tray::hidden)
    }
}

fn configured_drive(personal: Option<&Path>, lang: Language) -> Result<Option<Arc<Drive>>> {
    let exe = std::env::current_exe().ok();
    let beside_exe = exe.as_deref().and_then(Path::parent);
    DesktopConfig::configured(personal, beside_exe, lang)?
        .map(|config| Drive::new(config.credentials()).map(Arc::new))
        .transpose()
}

async fn import_audio(input: ImportInput, target: Folder, lang: Language) -> Result<ImportedAudio> {
    let (directory, staging, drive) = match target {
        Folder::Local(path) => (path, None, None),
        Folder::Drive(id) => {
            let staging = tempfile::tempdir()?;
            (staging.path().to_owned(), Some(staging), Some(id))
        }
    };
    let path = match input {
        ImportInput::Link(url) => link_import::from_url(url, directory, lang).await?,
        ImportInput::File(path) => link_import::from_file(path, directory, lang).await?,
    };
    Ok(match drive {
        Some(folder) => ImportedAudio::Drive(UploadRequest {
            folder,
            paths: vec![path],
            _temporary: staging,
        }),
        None => ImportedAudio::Local(path),
    })
}

impl Drop for MixApp {
    fn drop(&mut self) {
        if self.save_at.is_some() {
            self.save();
        }
    }
}

impl eframe::App for MixApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive();
        if let Some(deadline) = self.save_at {
            if deadline <= Instant::now() {
                self.save();
            } else {
                context.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
            }
        }
        let snapshot = self.player.snapshot();
        if let Some(error) = &snapshot.error {
            self.error(error.clone());
        }
        #[cfg(windows)]
        {
            self.update_taskbar(context, &snapshot);
            if self.hide_on_close(context) {
                return;
            }
        }
        self.transport(context, &snapshot);
        self.sidebar(context);
        self.library_panel(context, &snapshot);
        self.sources_popup(context);
        self.link_import_popup(context);
        if self.popup == Popup::None
            && !context.wants_keyboard_input()
            && context.input(|input| input.key_pressed(egui::Key::Space))
        {
            self.toggle_play(&snapshot);
        }
        if snapshot.playing {
            context.request_repaint_after(Duration::from_millis(240));
        }
    }
}
