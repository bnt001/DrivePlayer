use crate::{
    ImportInput, MixApp, Popup, View,
    icons::{self, ButtonStyle, Icon},
    library::{Folder, Location, Repeat, TrackRef},
    link_import::{self, Provider},
    player::{Command, Snapshot},
    theme::{self, Theme},
};
use eframe::egui::{
    self, Align, Align2, FontId, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, StrokeKind,
    TextEdit, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use std::{sync::Arc, time::Duration};

struct TrackDrag {
    tracks: Arc<[TrackRef]>,
    index: usize,
}

impl MixApp {
    pub fn sidebar(&mut self, context: &egui::Context) {
        let theme = self.theme;
        let lang = self.lang();
        egui::SidePanel::left("navigation")
            .exact_width(166.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(theme.sidebar)
                    .inner_margin(Margin::same(13)),
            )
            .show(context, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.image((self.logo.id(), vec2(30.0, 30.0)));
                    ui.label(
                        RichText::new(crate::APP_NAME)
                            .font(FontId::new(17.5, theme::bold_family()))
                            .color(theme.sidebar_ink),
                    );
                });
                ui.add_space(20.0);
                for (view, icon, title) in [
                    (View::Home, Icon::Home, lang.text("Ana menü", "Home")),
                    (
                        View::All,
                        Icon::Library,
                        lang.text("Tüm parçalar", "All tracks"),
                    ),
                    (
                        View::Favorites,
                        Icon::Heart,
                        lang.text("Favoriler", "Favorites"),
                    ),
                    (View::Queue, Icon::Queue, lang.text("Çalma sırası", "Queue")),
                ] {
                    let selected =
                        self.view == view || (view == View::Home && self.view.source().is_some());
                    if navigation(ui, theme, icon, title, selected).clicked() {
                        self.select_view(view);
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    let settings = navigation(
                        ui,
                        theme,
                        Icon::Settings,
                        lang.text("Ayarlar", "Settings"),
                        self.view == View::Settings,
                    );
                    if matches!(self.update_status, crate::update::Status::Available(_)) {
                        ui.painter().circle_filled(
                            pos2(settings.rect.right() - 13.0, settings.rect.center().y),
                            3.5,
                            theme.panel_accent,
                        );
                    }
                    if settings.clicked() {
                        self.popup = Popup::None;
                        self.select_view(View::Settings);
                    }
                    if navigation(
                        ui,
                        theme,
                        Icon::Sources,
                        lang.text("Kaynaklar", "Sources"),
                        self.popup == Popup::Sources,
                    )
                    .clicked()
                    {
                        self.popup = if self.popup == Popup::Sources {
                            Popup::None
                        } else {
                            Popup::Sources
                        };
                    }
                    if self.connected {
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                            ui.painter()
                                .circle_filled(rect.center(), 3.0, theme.panel_accent);
                            ui.label(
                                RichText::new(lang.text("Drive bağlı", "Drive connected"))
                                    .size(11.5)
                                    .color(theme.sidebar_muted),
                            );
                        });
                    }
                });
            });
    }

    pub fn library_panel(&mut self, context: &egui::Context, playback: &Snapshot) {
        let theme = self.theme;
        let lang = self.lang();
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(theme.canvas)
                    .inner_margin(Margin::symmetric(24, 20)),
            )
            .show(context, |ui| {
                if self.view == View::Settings {
                    self.settings_view(ui);
                    return;
                }
                let heading = match &self.view {
                    View::Home => lang.text("Klasörler", "Folders").into(),
                    View::All => lang.text("Tüm parçalar", "All tracks").into(),
                    View::Favorites => lang.text("Favoriler", "Favorites").into(),
                    View::Queue => lang.text("Çalma sırası", "Queue").into(),
                    View::Folder(folder) => self.folder_name(folder),
                    View::Subfolder { name, .. } => name.clone(),
                    View::Settings => unreachable!(),
                };
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 44.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if self.view != View::Queue {
                            if icons::button(
                                ui,
                                theme,
                                Icon::AddFolder,
                                lang.text("Klasör ekle", "Add folder"),
                                ButtonStyle::Plain,
                                true,
                                36.0,
                            )
                            .clicked()
                            {
                                self.popup = Popup::Sources;
                            }
                            if icons::button(
                                ui,
                                theme,
                                Icon::Refresh,
                                lang.text("Yenile", "Refresh"),
                                ButtonStyle::Plain,
                                true,
                                36.0,
                            )
                            .clicked()
                            {
                                self.refresh();
                            }
                            if let Some(Folder::Drive(id)) = self.view.directory()
                                && icons::button(
                                    ui,
                                    theme,
                                    Icon::External,
                                    lang.text("Drive’da aç", "Open in Drive"),
                                    ButtonStyle::Plain,
                                    true,
                                    36.0,
                                )
                                .clicked()
                            {
                                self.open_drive_folder(&id.clone());
                            }
                            if let Some(Folder::Drive(id)) = self.view.directory()
                                && icons::button(
                                    ui,
                                    theme,
                                    Icon::Upload,
                                    lang.text(
                                        "Bu klasöre parça yükle",
                                        "Upload tracks to this folder",
                                    ),
                                    ButtonStyle::Plain,
                                    self.connected
                                        && !self.auth_busy
                                        && !self.upload_busy
                                        && !self.link_busy
                                        && self.upload_permission.is_none(),
                                    36.0,
                                )
                                .clicked()
                            {
                                self.choose_upload_files(id.clone());
                            }
                            if icons::button(
                                ui,
                                theme,
                                Icon::Sources,
                                lang.text("Bağlantıdan parça ekle", "Add track from link"),
                                ButtonStyle::Plain,
                                !self.link_busy,
                                36.0,
                            )
                            .clicked()
                            {
                                self.open_link_import();
                            }
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(theme.title(&heading, 29.0)).truncate())
                                .on_hover_text(&heading);
                        });
                    },
                );
                ui.add_space(3.0);
                self.status_row(ui);
                match self.view {
                    View::Home => self.folder_list(ui),
                    _ => self.track_list(ui, playback),
                }
            });
    }

    pub(crate) fn status_row(&mut self, ui: &mut Ui) {
        let theme = self.theme;
        let lang = self.lang();
        if self.link_busy {
            ui.spinner();
        }
        if self.upload_busy || self.upload_permission.is_some() {
            ui.horizontal_wrapped(|ui| {
                if self.upload_busy || self.auth_busy {
                    ui.spinner();
                }
                if let Some(request) = &self.upload_permission {
                    ui.label(secondary(theme, lang.tracks(request.paths.len())));
                    if ui
                        .add_enabled(
                            !self.auth_busy,
                            egui::Button::new(lang.text("Yükleme izni ver", "Grant upload access")),
                        )
                        .on_hover_text(lang.text(
                            "Google Drive’daki dosyaları yönetme izni ister.",
                            "Requests permission to manage files in Google Drive.",
                        ))
                        .clicked()
                    {
                        self.sign_in_with_access(true);
                    }
                    if ui
                        .add_enabled(
                            !self.auth_busy,
                            egui::Button::new(lang.text("Vazgeç", "Cancel")),
                        )
                        .clicked()
                    {
                        self.upload_permission = None;
                        self.status = None;
                    }
                } else {
                    ui.label(secondary(
                        theme,
                        lang.text("Drive’a yükleniyor", "Uploading to Drive"),
                    ));
                }
            });
        }
        if let Some((text, is_error)) = self.status.clone() {
            Frame::new()
                .fill(theme.surface)
                .corner_radius(8)
                .stroke(Stroke::new(1.0_f32, theme.border))
                .inner_margin(Margin::symmetric(9, 4))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 22.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            if icons::button(
                                ui,
                                theme,
                                Icon::Close,
                                lang.text("Bildirimi kapat", "Dismiss message"),
                                ButtonStyle::Plain,
                                true,
                                24.0,
                            )
                            .clicked()
                            {
                                self.status = None;
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                let color = if is_error {
                                    theme.error
                                } else {
                                    theme.panel_ink
                                };
                                ui.add(
                                    egui::Label::new(RichText::new(&text).size(12.5).color(color))
                                        .truncate(),
                                )
                                .on_hover_text(text);
                            });
                        },
                    );
                });
        }
    }

    fn folder_list(&mut self, ui: &mut Ui) {
        let lang = self.lang();
        let theme = self.theme;
        if self.settings.folders.is_empty() {
            ui.add_space(43.0);
            ui.vertical_centered(|ui| {
                if icons::button(
                    ui,
                    theme,
                    Icon::AddFolder,
                    lang.text("İlk klasörü ekle", "Add your first folder"),
                    ButtonStyle::Primary,
                    true,
                    60.0,
                )
                .clicked()
                {
                    self.popup = Popup::Sources;
                }
                ui.label(
                    RichText::new(lang.text(
                        "Bilgisayarından veya Google Drive’dan bir müzik klasörü ekle.",
                        "Add a music folder from your computer or Google Drive.",
                    ))
                    .color(theme.muted),
                );
            });
            return;
        }
        let mut open = None;
        let mut remove = None;
        egui::ScrollArea::vertical()
            .id_salt("folders")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for folder in &self.settings.folders {
                    let index = self.indexes.get(folder);
                    let name = self.folder_name(folder);
                    let detail = if index.is_some_and(|index| index.request.is_some()) {
                        lang.text("Taranıyor…", "Scanning…").into()
                    } else if matches!(&folder, Folder::Drive(_)) && !self.connected {
                        lang.text(
                            "Google Drive · giriş gerekli",
                            "Google Drive · sign-in required",
                        )
                        .into()
                    } else {
                        format!(
                            "{} · {}",
                            folder.source_name(lang),
                            lang.tracks(index.map_or(0, |entry| entry.tracks.len()))
                        )
                    };
                    let tooltip = match folder {
                        Folder::Local(path) => path.display().to_string(),
                        Folder::Drive(id) => format!("Google Drive · {id}"),
                    };
                    ui.push_id(folder, |ui| {
                        let card =
                            ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
                                Frame::new()
                                    .fill(theme.surface)
                                    .corner_radius(10)
                                    .stroke(Stroke::new(1.0_f32, theme.border))
                                    .inner_margin(Margin::symmetric(11, 6))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.allocate_ui_with_layout(
                                            vec2(ui.available_width(), 44.0),
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if icons::button(
                                                    ui,
                                                    theme,
                                                    Icon::Remove,
                                                    lang.text(
                                                        "Klasörü arşivden kaldır",
                                                        "Remove folder from library",
                                                    ),
                                                    ButtonStyle::Plain,
                                                    true,
                                                    32.0,
                                                )
                                                .clicked()
                                                {
                                                    remove = Some(folder.clone());
                                                }
                                                let (arrow, _) = ui.allocate_exact_size(
                                                    vec2(32.0, 32.0),
                                                    Sense::hover(),
                                                );
                                                icons::paint(
                                                    ui.painter(),
                                                    Icon::ArrowRight,
                                                    arrow.center(),
                                                    17.0,
                                                    theme.panel_muted,
                                                );
                                                ui.with_layout(
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        mark_tile(ui, theme, Icon::Folder, 36.0);
                                                        ui.vertical(|ui| {
                                                            ui.spacing_mut().item_spacing.y = 3.0;
                                                            ui.add(
                                                                egui::Label::new(panel_title(
                                                                    theme, &name, 15.0,
                                                                ))
                                                                .truncate(),
                                                            );
                                                            ui.add(
                                                                egui::Label::new(secondary(
                                                                    theme, detail,
                                                                ))
                                                                .truncate(),
                                                            );
                                                        });
                                                    },
                                                );
                                            },
                                        );
                                    });
                            });
                        let response = card
                            .response
                            .on_hover_text(tooltip)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        response
                            .widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
                        if response.hovered() || response.has_focus() {
                            ui.painter().rect_stroke(
                                response.rect,
                                10,
                                Stroke::new(1.0_f32, theme.panel_accent),
                                StrokeKind::Inside,
                            );
                        }
                        if response.clicked() {
                            open = Some(folder.clone());
                        }
                    });
                }
            });
        if let Some(folder) = remove {
            self.remove_folder(&folder);
        } else if let Some(folder) = open {
            self.select_view(View::Folder(folder));
        }
    }

    fn track_list(&mut self, ui: &mut Ui, playback: &Snapshot) {
        let lang = self.lang();
        let theme = self.theme;
        if self.view != View::Queue {
            self.search(ui);
        }
        let tracks = self.visible_tracks(playback);
        let in_queue = self.view == View::Queue;
        let scope = self.view.order_scope();
        let reorder = scope.is_some() && self.query.trim().is_empty();
        let first_movable = if in_queue {
            playback.current.map_or(0, |index| index + 1)
        } else {
            0
        };
        let can_move = (in_queue || reorder) && tracks.len().saturating_sub(first_movable) > 1;
        let scanning = match self.view.source() {
            Some(folder) => self
                .indexes
                .get(folder)
                .is_some_and(|entry| entry.request.is_some()),
            None => self.indexes.values().any(|entry| entry.request.is_some()),
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(lang.tracks(tracks.len()))
                    .size(12.5)
                    .color(theme.muted),
            );
            if in_queue && let Some(current) = playback.current {
                ui.label(secondary(
                    theme,
                    format!(
                        "{} {}",
                        lang.text("Sıradaki", "Up next"),
                        tracks.len().saturating_sub(current + 1),
                    ),
                ));
            }
            if let Some(scope) = scope.as_ref()
                && self
                    .settings
                    .track_orders
                    .iter()
                    .any(|order| &order.scope == scope)
                && ui
                    .button(lang.text("Alfabetik sırala", "Sort alphabetically"))
                    .clicked()
            {
                self.reset_library_order();
            }
            if scanning && !in_queue {
                ui.spinner();
            }
            if !tracks.is_empty()
                && self.view != View::Queue
                && icons::button(
                    ui,
                    theme,
                    Icon::Play,
                    lang.text("Listeyi oynat", "Play list"),
                    ButtonStyle::Plain,
                    true,
                    26.0,
                )
                .clicked()
            {
                self.player.send(Command::Start(tracks.clone(), None));
            }
            if let Some(folder) = self.view.source()
                && let Some(entry) = self.indexes.get(folder)
                && !entry.tracks.is_empty()
                && icons::button(
                    ui,
                    theme,
                    Icon::Download,
                    lang.text("Klasörü indir", "Download folder"),
                    ButtonStyle::Plain,
                    true,
                    28.0,
                )
                .clicked()
            {
                let tracks: Vec<_> = entry
                    .tracks
                    .iter()
                    .filter(|track| self.view.includes(track))
                    .cloned()
                    .collect();
                self.download_tracks(tracks);
            }
        });
        if tracks.is_empty() {
            let message = match &self.view {
                View::Queue => lang.text(
                    "Bir parça açınca çalma sıran burada görünür.",
                    "Your queue will appear here when you play a track.",
                ),
                View::Favorites => lang.text(
                    "Bir parçanın yanındaki kalple favorilerine ekle.",
                    "Select the heart beside a track to add it to favorites.",
                ),
                _ if matches!(self.view.source(), Some(Folder::Drive(_))) && !self.connected => {
                    lang.text(
                        "Bu klasörü açmak için Google Drive’a giriş yap.",
                        "Sign in to Google Drive to open this folder.",
                    )
                }
                _ if scanning => {
                    lang.text("Müzik klasörü taranıyor…", "Scanning the music folder…")
                }
                _ if !self.query.is_empty() => lang.text(
                    "Aramana uyan parça bulunamadı.",
                    "No tracks match your search.",
                ),
                View::Folder(_) | View::Subfolder { .. } => lang.text(
                    "Bu klasörde çalınabilir parça bulunamadı.",
                    "No playable tracks were found in this folder.",
                ),
                _ => lang.text(
                    "Tüm parçaları görmek için bir müzik klasörü ekle.",
                    "Add a music folder to browse your tracks.",
                ),
            };
            ui.add_space(22.0);
            ui.label(RichText::new(message).color(theme.muted));
            if matches!(self.view.source(), Some(Folder::Drive(_)))
                && !self.connected
                && ui
                    .button(lang.text("Google Drive’a bağlan", "Connect to Google Drive"))
                    .clicked()
            {
                self.popup = Popup::Sources;
            }
            return;
        }

        let active_key = playback.track().map(|track| track.key());
        let mut chosen = None;
        let mut folder_link = None;
        let mut moved = None;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("tracks", &self.view))
            .auto_shrink([false, false]);
        const ROW_HEIGHT: f32 = 53.0;
        if let Some(key) = self.scroll_to_track.take()
            && let Some(index) = tracks.iter().position(|track| track.key() == key)
        {
            let offset = index as f32 * (ROW_HEIGHT + ui.spacing().item_spacing.y);
            scroll = scroll.vertical_scroll_offset((offset - ui.available_height() * 0.4).max(0.0));
        }
        scroll.show_rows(ui, ROW_HEIGHT, tracks.len(), |ui, rows| {
            for index in rows {
                let track = &tracks[index];
                let key = track.key();
                let current = if in_queue {
                    playback.current == Some(index)
                } else {
                    active_key.as_ref() == Some(&key)
                };
                let movable = can_move && index >= first_movable;
                let title_color = if current {
                    theme.selected_ink
                } else {
                    theme.panel_ink
                };
                ui.push_id(index, |ui| {
                    let row = Frame::new()
                        .fill(if current {
                            theme.selected
                        } else {
                            theme.surface
                        })
                        .corner_radius(8)
                        .inner_margin(Margin::symmetric(9, 5))
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                vec2(ui.available_width(), 43.0),
                                Layout::right_to_left(Align::Center),
                                |ui| {
                                    if can_move {
                                        if movable {
                                            let label = lang
                                                .text("Sıralamak için sürükle", "Drag to reorder");
                                            let grip = ui
                                                .dnd_drag_source(
                                                    ui.id().with("track-grip"),
                                                    TrackDrag {
                                                        tracks: tracks.clone(),
                                                        index,
                                                    },
                                                    |ui| {
                                                        let (rect, _) = ui.allocate_exact_size(
                                                            vec2(25.0, 30.0),
                                                            Sense::hover(),
                                                        );
                                                        icons::paint(
                                                            ui.painter(),
                                                            Icon::Grip,
                                                            rect.center(),
                                                            17.0,
                                                            theme.panel_muted,
                                                        );
                                                    },
                                                )
                                                .response;
                                            grip.widget_info(|| {
                                                WidgetInfo::labeled(WidgetType::Button, true, label)
                                            });
                                            let grip = grip
                                                .on_hover_cursor(egui::CursorIcon::Grab)
                                                .on_hover_text(label);
                                            grip.context_menu(|ui| {
                                                if ui
                                                    .add_enabled(
                                                        index > first_movable,
                                                        egui::Button::new(
                                                            lang.text("Yukarı taşı", "Move up"),
                                                        ),
                                                    )
                                                    .clicked()
                                                {
                                                    moved = Some((index, index - 1));
                                                    ui.close_menu();
                                                }
                                                if ui
                                                    .add_enabled(
                                                        index + 1 < tracks.len(),
                                                        egui::Button::new(
                                                            lang.text("Aşağı taşı", "Move down"),
                                                        ),
                                                    )
                                                    .clicked()
                                                {
                                                    moved = Some((index, index + 1));
                                                    ui.close_menu();
                                                }
                                            });
                                        } else {
                                            ui.add_space(25.0 + ui.spacing().item_spacing.x);
                                        }
                                    }
                                    self.favorite_button(ui, track, &key, 32.0);
                                    self.download_button(ui, track, &key, 32.0);
                                    if icons::button(
                                        ui,
                                        theme,
                                        Icon::Play,
                                        lang.text("Parçayı çal", "Play track"),
                                        ButtonStyle::Plain,
                                        true,
                                        32.0,
                                    )
                                    .clicked()
                                    {
                                        chosen = Some(index);
                                    }
                                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                        if self.view == View::Queue && !current {
                                            ui.add_sized(
                                                [30.0, 28.0],
                                                egui::Label::new(secondary(
                                                    theme,
                                                    (index + 1).to_string(),
                                                )),
                                            );
                                        } else {
                                            let icon =
                                                if current { Icon::Mark } else { Icon::Music };
                                            mark_tile(ui, theme, icon, 30.0);
                                        }
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            if ui
                                                .add(
                                                    egui::Label::new(
                                                        panel_title(theme, track.title(), 14.0)
                                                            .color(title_color),
                                                    )
                                                    .truncate()
                                                    .sense(Sense::click()),
                                                )
                                                .on_hover_text(format!(
                                                    "{} · {}",
                                                    track.title(),
                                                    lang.text(
                                                        "Çalmak için çift tıkla",
                                                        "Double-click to play"
                                                    )
                                                ))
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .double_clicked()
                                            {
                                                chosen = Some(index);
                                            }
                                            if ui
                                                .add(
                                                    egui::Label::new(
                                                        secondary(theme, track.folder.as_ref())
                                                            .color(theme.panel_accent),
                                                    )
                                                    .truncate()
                                                    .sense(Sense::click()),
                                                )
                                                .on_hover_text(format!(
                                                    "{} · {}",
                                                    lang.text("Klasöre git", "Go to folder"),
                                                    track.folder
                                                ))
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                folder_link = Some(track.clone());
                                            }
                                        });
                                    });
                                },
                            );
                        });
                    if movable
                        && let Some(drag) = row.response.dnd_hover_payload::<TrackDrag>()
                        && Arc::ptr_eq(&drag.tracks, &tracks)
                        && drag.index >= first_movable
                        && drag.index != index
                    {
                        let y = if drag.index < index {
                            row.response.rect.bottom()
                        } else {
                            row.response.rect.top()
                        };
                        ui.painter().hline(
                            row.response.rect.x_range(),
                            y,
                            Stroke::new(2.0_f32, theme.panel_accent),
                        );
                        if row.response.dnd_release_payload::<TrackDrag>().is_some() {
                            moved = Some((drag.index, index));
                        }
                    }
                });
            }
        });
        if let Some((from, to)) = moved {
            if in_queue {
                self.player.send(Command::MoveUpcoming(tracks, from, to));
            } else {
                self.move_library_track(&tracks, from, to);
            }
        } else if let Some(track) = folder_link {
            self.open_track_folder(&track, false);
        } else if let Some(index) = chosen {
            if self.view == View::Queue {
                self.player.send(Command::Jump(tracks, index));
            } else {
                self.player.send(Command::Start(tracks, Some(index)));
            }
        }
    }

    fn search(&mut self, ui: &mut Ui) {
        let theme = self.theme;
        let lang = self.lang();
        Frame::new()
            .fill(theme.surface)
            .corner_radius(9)
            .stroke(Stroke::new(1.0_f32, theme.border))
            .inner_margin(Margin::symmetric(9, 4))
            .show(ui, |ui| {
                ui.visuals_mut().override_text_color = Some(theme.panel_ink);
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(vec2(19.0, 23.0), Sense::hover());
                    icons::paint(
                        ui.painter(),
                        Icon::Search,
                        icon.center(),
                        16.0,
                        theme.panel_muted,
                    );
                    ui.add_sized(
                        [ui.available_width(), 25.0],
                        TextEdit::singleline(&mut self.query)
                            .frame(false)
                            .hint_text(
                                RichText::new(
                                    lang.text("Parça veya klasör ara", "Search tracks or folders"),
                                )
                                .color(theme.panel_muted),
                            ),
                    );
                });
            });
    }

    pub fn transport(&mut self, context: &egui::Context, playback: &Snapshot) {
        let theme = self.theme;
        let lang = self.lang();
        let bar = egui::TopBottomPanel::bottom("player")
            .exact_height(105.0)
            .frame(
                Frame::new()
                    .fill(theme.surface)
                    .stroke(Stroke::new(1.0_f32, theme.border))
                    .inner_margin(Margin::symmetric(16, 9)),
            )
            .show(context, |ui| {
                let width = ui.available_width();
                let center_width = 198.0;
                let flank_width = ((width - center_width) / 2.0).max(164.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_ui_with_layout(
                        vec2(flank_width, 54.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.set_min_size(vec2(flank_width, 54.0));
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let current = playback.track();
                            if let Some(track) = current {
                                let key = track.key();
                                self.download_button(ui, track, &key, 28.0);
                                self.favorite_button(ui, track, &key, 28.0);
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 9.0;
                                record_tile(ui, theme);
                                let label = current.map_or(
                                    lang.text("Parça seçilmedi", "No track selected"),
                                    |track| track.title(),
                                );
                                let detail = if playback.loading {
                                    lang.text("Parça açılıyor…", "Opening track…")
                                } else if playback.fading {
                                    lang.text("Geçiş yapılıyor", "Crossfading")
                                } else {
                                    current.map_or("", |track| match track.location {
                                        Location::Drive { .. } => "Google Drive",
                                        Location::Local(_) => track.folder.as_ref(),
                                    })
                                };
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    let title = ui.add(
                                        egui::Label::new(panel_title(theme, label, 14.0))
                                            .truncate()
                                            .sense(if current.is_some() {
                                                Sense::click()
                                            } else {
                                                Sense::hover()
                                            }),
                                    );
                                    if let Some(track) = current
                                        && title
                                            .on_hover_text(format!(
                                                "{} · {label}",
                                                lang.text("Parçaya git", "Go to track")
                                            ))
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                    {
                                        self.open_track_folder(track, true);
                                    }
                                    if !detail.is_empty() {
                                        ui.add(
                                            egui::Label::new(secondary(theme, detail)).truncate(),
                                        );
                                    }
                                });
                            });
                        },
                    );

                    ui.allocate_ui_with_layout(
                        vec2(center_width, 54.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_min_size(vec2(center_width, 54.0));
                            ui.spacing_mut().item_spacing.x = 5.0;
                            self.playback_controls(ui, playback);
                        },
                    );

                    ui.allocate_ui_with_layout(
                        vec2(flank_width, 54.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.set_min_size(vec2(flank_width, 54.0));
                            ui.spacing_mut().item_spacing.x = 7.0;
                            let queue_open = self.view == View::Queue;
                            if icons::button(
                                ui,
                                theme,
                                Icon::Queue,
                                lang.text("Çalma sırası", "Play queue"),
                                ButtonStyle::Toggle(queue_open),
                                true,
                                28.0,
                            )
                            .clicked()
                            {
                                if queue_open {
                                    self.select_view(self.view_before_queue.clone());
                                } else {
                                    self.select_view(View::Queue);
                                    self.scroll_to_track =
                                        playback.track().map(|track| track.key());
                                }
                            }
                            let title = format!(
                                "{} · {:.0}%",
                                lang.text("Ses seviyesi", "Volume"),
                                self.settings.volume * 100.0
                            );
                            let mut volume = self.settings.volume;
                            let response = accent_slider(ui, theme, &mut volume, 1.0, true, 74.0)
                                .on_hover_text(title);
                            if response.changed() {
                                self.update_volume(volume);
                            }
                            let (icon, _) =
                                ui.allocate_exact_size(vec2(22.0, 20.0), Sense::hover());
                            let glyph = if self.settings.volume > 0.0 {
                                Icon::Volume
                            } else {
                                Icon::Muted
                            };
                            icons::paint(
                                ui.painter(),
                                glyph,
                                icon.center(),
                                18.0,
                                theme.panel_muted,
                            );
                        },
                    );
                });

                let time = playback.position.as_secs_f32();
                let duration = playback.duration.map(|time| time.as_secs_f32());
                ui.horizontal(|ui| {
                    let mut value = self.seek_value.unwrap_or(time);
                    let before = RichText::new(format_time(value))
                        .monospace()
                        .size(11.0)
                        .color(theme.panel_muted);
                    ui.add_sized([49.0, 16.0], egui::Label::new(before));
                    let width = (ui.available_width() - 58.0).max(40.0);
                    let maximum = duration.unwrap_or(1.0).max(0.001);
                    let response = accent_slider(
                        ui,
                        theme,
                        &mut value,
                        maximum,
                        duration.is_some() && !playback.seeking,
                        width,
                    )
                    .on_hover_text(lang.text("Oynatma konumu", "Playback position"));
                    if response.drag_stopped() || (response.changed() && !response.dragged()) {
                        self.seek_value = None;
                        self.player
                            .send(Command::Seek(Duration::from_secs_f32(value)));
                    } else if response.dragged() {
                        self.seek_value = Some(value);
                    }
                    let after = RichText::new(duration.map_or_else(|| "–".into(), format_time))
                        .monospace()
                        .size(11.0)
                        .color(theme.panel_muted);
                    ui.add_sized([49.0, 16.0], egui::Label::new(after));
                });
            });
        if self.popup == Popup::None {
            let wheel = context.input(|input| {
                if input
                    .pointer
                    .hover_pos()
                    .is_some_and(|pos| bar.response.rect.contains(pos))
                {
                    input.raw_scroll_delta.y
                } else {
                    0.0
                }
            });
            if wheel != 0.0 {
                self.update_volume(self.settings.volume + 0.05 * wheel.signum());
            }
        }
    }

    fn playback_controls(&mut self, ui: &mut Ui, playback: &Snapshot) {
        let lang = self.lang();
        let theme = self.theme;
        let mut options = self.settings.playback;
        if icons::button(
            ui,
            theme,
            Icon::Shuffle,
            if options.shuffle {
                lang.text("Karıştırma açık · Kapat", "Shuffle on · Turn off")
            } else {
                lang.text("Karıştırma kapalı · Aç", "Shuffle off · Turn on")
            },
            ButtonStyle::Toggle(options.shuffle),
            true,
            32.0,
        )
        .clicked()
        {
            options.shuffle = !options.shuffle;
        }
        if icons::button(
            ui,
            theme,
            Icon::Previous,
            lang.text("Önceki parça", "Previous track"),
            ButtonStyle::Plain,
            playback.track().is_some(),
            33.0,
        )
        .clicked()
        {
            self.player.send(Command::Previous);
        }
        let (glyph, title) = if playback.loading {
            (Icon::Stop, lang.text("İptal", "Cancel"))
        } else if playback.playing {
            (Icon::Pause, lang.text("Duraklat", "Pause"))
        } else {
            (Icon::Play, lang.text("Oynat", "Play"))
        };
        if icons::button(ui, theme, glyph, title, ButtonStyle::Primary, true, 48.0).clicked() {
            self.toggle_play(playback);
        }
        if icons::button(
            ui,
            theme,
            Icon::Next,
            lang.text("Sonraki parça", "Next track"),
            ButtonStyle::Plain,
            playback.can_next,
            33.0,
        )
        .clicked()
        {
            self.player.send(Command::Next);
        }
        let (repeat_icon, label) = match options.repeat {
            Repeat::Off => (
                Icon::RepeatOff,
                lang.text(
                    "Tekrar kapalı · Listeyi tekrarla",
                    "Repeat off · Repeat all",
                ),
            ),
            Repeat::All => (
                Icon::Repeat,
                lang.text(
                    "Liste tekrarı açık · Parçayı tekrarla",
                    "Repeating all · Repeat track",
                ),
            ),
            Repeat::One => (
                Icon::RepeatOne,
                lang.text(
                    "Parça tekrarı açık · Tekrarı kapat",
                    "Repeating track · Turn repeat off",
                ),
            ),
        };
        if icons::button(
            ui,
            theme,
            repeat_icon,
            label,
            ButtonStyle::Toggle(options.repeat != Repeat::Off),
            true,
            32.0,
        )
        .clicked()
        {
            options.repeat = options.repeat.next_mode();
        }
        if options != self.settings.playback {
            self.settings.playback = options;
            self.update_playback_options();
        }
    }

    fn favorite_button(&mut self, ui: &mut Ui, track: &TrackRef, key: &str, size: f32) {
        let lang = self.lang();
        let favorite = self.settings.favorites.contains(key);
        let (glyph, label) = if favorite {
            (
                Icon::HeartFilled,
                lang.text("Favorilerden çıkar", "Remove from favorites"),
            )
        } else {
            (
                Icon::Heart,
                lang.text("Favorilere ekle", "Add to favorites"),
            )
        };
        if icons::button(
            ui,
            self.theme,
            glyph,
            label,
            ButtonStyle::Toggle(favorite),
            true,
            size,
        )
        .clicked()
        {
            self.favorite(track);
        }
    }

    fn download_button(&mut self, ui: &mut Ui, track: &TrackRef, key: &str, size: f32) {
        let lang = self.lang();
        let done = self
            .download_directory()
            .is_some_and(|base| self.is_downloaded(base, key));
        let pending = self.download_directory().is_some_and(|base| {
            self.pending_downloads
                .get(base)
                .is_some_and(|items| items.contains(key))
        });
        let (title, flavor) = if done {
            (lang.text("İndirildi", "Downloaded"), ButtonStyle::Completed)
        } else if pending {
            (
                lang.text("İndirme sırasında", "Queued for download"),
                ButtonStyle::Toggle(true),
            )
        } else if !track.can_download {
            (
                lang.text("İndirmeye izin verilmiyor", "Download is unavailable"),
                ButtonStyle::Plain,
            )
        } else {
            (
                lang.text("Parçayı indir", "Download track"),
                ButtonStyle::Plain,
            )
        };
        if icons::button(
            ui,
            self.theme,
            Icon::Download,
            title,
            flavor,
            track.can_download && !done && !pending,
            size,
        )
        .clicked()
        {
            self.download_tracks(std::iter::once(track.clone()));
        }
    }

    pub fn link_import_popup(&mut self, context: &egui::Context) {
        if self.popup != Popup::ImportLink {
            return;
        }
        let lang = self.lang();
        let theme = self.theme;
        let mut visible = true;
        egui::Window::new(lang.text("Bağlantıdan parça ekle", "Add track from link"))
            .id(egui::Id::new("import-link"))
            .open(&mut visible)
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                ui.visuals_mut().override_text_color = Some(theme.panel_ink);
                if self.link_targets.is_empty() {
                    ui.label(lang.text(
                        "Parçanın kaydedileceği bir müzik klasörü ekle.",
                        "Add a music folder to save the track.",
                    ));
                    if ui.button(lang.text("Kaynakları aç", "Open sources")).clicked() {
                        self.popup = Popup::Sources;
                    }
                    return;
                }
                let field = ui.add(
                    TextEdit::singleline(&mut self.link_input)
                        .hint_text("https://…")
                        .desired_width(ui.available_width()),
                );
                if std::mem::take(&mut self.link_focus) {
                    field.request_focus();
                }
                ui.horizontal(|ui| {
                    ui.label(lang.text("Hedef klasör", "Destination folder"));
                    egui::ComboBox::from_id_salt("link-folder")
                        .selected_text(&self.link_targets[self.link_target].name)
                        .show_ui(ui, |ui| {
                            for (index, target) in self.link_targets.iter().enumerate() {
                                let label = format!("{} · {}", target.name, target.directory.source_name(lang));
                                ui.selectable_value(&mut self.link_target, index, label);
                            }
                        });
                });
                let target_requires_google = matches!(self.link_targets[self.link_target].directory, Folder::Drive(_));
                let ready = !self.link_busy && !self.upload_busy && !self.auth_busy
                    && self.upload_permission.is_none() && (!target_requires_google || self.connected);
                if target_requires_google && !self.connected {
                    ui.label(secondary(theme, lang.text(
                        "Bu klasöre eklemek için Google Drive’a bağlan.",
                        "Connect to Google Drive to add a track to this folder.",
                    )));
                }
                let url = link_import::parse(&self.link_input);
                let provider = url.as_ref().and_then(link_import::provider);
                let detail = match provider {
                    Some(Provider::SoundCloud) => lang.text(
                        "SoundCloud’da sanatçı indirmeyi açtıysa Dosyayı indir seçeneği orijinal dosyayı verir. İndirdiğin dosyayı burada seçebilirsin.",
                        "If the artist enabled downloads, SoundCloud’s Download file option gives you the original. Select that file here after downloading.",
                    ),
                    Some(Provider::YouTube) => lang.text(
                        "YouTube sayfa bağlantısı ses dosyası olarak indirilemiyor. Varsa yayıncının dosya bağlantısını kullan.",
                        "A YouTube page link cannot be downloaded as audio. Use the creator’s file link when available.",
                    ),
                    Some(Provider::Spotify) => lang.text(
                        "Spotify bağlantısı dışa aktarılabilir ses dosyası sağlamıyor. Parçanın yayıncıdan aldığın dosyasını ekleyebilirsin.",
                        "Spotify links do not provide exportable audio files. You can add a copy from the publisher.",
                    ),
                    Some(Provider::StreamingService) => lang.text(
                        "Bu servis için doğrudan verilen bir ses dosyası bağlantısı veya orijinal dosya gerekiyor.",
                        "This service requires a direct audio file link or the original file.",
                    ),
                    None if url.is_none() && !self.link_input.trim().is_empty() => lang.text(
                        "Geçerli bir HTTPS bağlantısı gir.",
                        "Enter a valid HTTPS link.",
                    ),
                    None => lang.text(
                        "Doğrudan ses dosyası bağlantısını yapıştır. Orijinal kalite korunur.",
                        "Paste a direct audio file link. Its original quality is preserved.",
                    ),
                };
                ui.label(secondary(theme, detail));
                ui.horizontal_wrapped(|ui| {
                    if let Some(url) = url {
                        if provider.is_some() {
                            if ui.button(lang.text("Kaynağı aç", "Open source")).clicked()
                                && open::that_detached(url.as_str()).is_err()
                            {
                                self.error(lang.text("Kaynak açılamadı.", "Could not open the source."));
                            }
                        } else if ui.add_enabled(
                            ready,
                            egui::Button::new(lang.text("İndir ve ekle", "Download and add")),
                        ).clicked() || (ready && field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))) {
                            self.start_link_import(ImportInput::Link(url));
                        }
                    }
                    if ui.add_enabled(
                        ready,
                        egui::Button::new(lang.text("Dosya seç", "Choose file")),
                    ).clicked() {
                        self.choose_link_import_file();
                    }
                    if target_requires_google && !self.connected
                        && ui.button(lang.text("Kaynakları aç", "Open sources")).clicked()
                    {
                        self.popup = Popup::Sources;
                    }
                });
            });
        if self.popup != Popup::ImportLink
            || !visible
            || context.input(|input| input.key_pressed(egui::Key::Escape))
        {
            if self.popup == Popup::ImportLink {
                self.popup = Popup::None;
            }
            self.link_input.clear();
        }
    }

    pub fn sources_popup(&mut self, context: &egui::Context) {
        if self.popup != Popup::Sources {
            return;
        }
        let lang = self.lang();
        let theme = self.theme;
        let mut visible = true;
        egui::Window::new(lang.text("Müzik kaynakları", "Music sources"))
            .id(egui::Id::new("sources-popup"))
            .open(&mut visible)
            .collapsible(false)
            .resizable(false)
            .default_width(450.0)
            .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                ui.visuals_mut().override_text_color = Some(theme.panel_ink);
                ui.label(panel_title(
                    theme,
                    lang.text("Bilgisayar klasörleri", "Computer folders"),
                    17.0,
                ));
                ui.label(secondary(
                    theme,
                    lang.text(
                        "Dosya Gezgini’nde görünen Drive klasörlerini de seçebilirsin.",
                        "You can also select Drive folders shown in File Explorer.",
                    ),
                ));
                if ui
                    .button(lang.text("Klasör seç", "Choose folders"))
                    .clicked()
                {
                    self.add_local();
                }
                ui.add_space(4.0);
                ui.separator();
                ui.label(panel_title(theme, "Google Drive", 17.0));
                ui.horizontal(|ui| {
                    let label = if self.connected {
                        lang.text("Google hesabını değiştir", "Switch Google account")
                    } else {
                        lang.text("Google ile giriş yap", "Sign in with Google")
                    };
                    let button = egui::Button::new(RichText::new(label).color(theme.on_accent))
                        .fill(theme.accent);
                    if ui
                        .add_enabled(
                            !self.auth_busy && !self.upload_busy && !self.link_busy,
                            button,
                        )
                        .clicked()
                    {
                        self.sign_in();
                    }
                    if self.connected
                        && ui
                            .add_enabled(
                                !self.auth_busy && !self.upload_busy && !self.link_busy,
                                egui::Button::new(lang.text("Çıkış yap", "Sign out")),
                            )
                            .clicked()
                    {
                        self.sign_out();
                    }
                    if self.auth_busy {
                        ui.spinner();
                    }
                });
                if self.connected {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [305.0, 29.0],
                            TextEdit::singleline(&mut self.folder_input).hint_text(lang.text(
                                "Drive klasörü bağlantısı veya kimliği",
                                "Drive folder link or ID",
                            )),
                        );
                        if icons::button(
                            ui,
                            theme,
                            Icon::AddFolder,
                            lang.text("Klasörü ekle", "Add folder"),
                            ButtonStyle::Plain,
                            !self.auth_busy,
                            32.0,
                        )
                        .clicked()
                        {
                            self.add_drive();
                        }
                    });
                }
                egui::CollapsingHeader::new(lang.text("Gelişmiş", "Advanced"))
                    .id_salt("google-advanced")
                    .show(ui, |ui| {
                        if ui
                            .add_enabled(
                                !self.auth_busy,
                                egui::Button::new(lang.text(
                                    "Kişisel OAuth JSON seç",
                                    "Choose a personal OAuth JSON",
                                )),
                            )
                            .clicked()
                        {
                            self.import_oauth();
                        }
                    });
                self.status_row(ui);
            });
        if !visible {
            self.popup = Popup::None;
        }
    }
}

fn navigation(ui: &mut Ui, theme: Theme, icon: Icon, title: &str, active: bool) -> egui::Response {
    let response = ui.allocate_response(vec2(ui.available_width(), 36.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, title));
    let rect = response.rect;
    let painter = ui.painter_at(rect);
    if active || response.hovered() || response.has_focus() {
        painter.rect_filled(rect, 8, if active { theme.selected } else { theme.hover });
    }
    if active {
        painter.rect_filled(
            Rect::from_min_size(pos2(rect.left(), rect.center().y - 8.0), vec2(2.5, 16.0)),
            1,
            theme.panel_accent,
        );
    }
    let color = if active {
        theme.selected_ink
    } else if response.hovered() || response.has_focus() {
        theme.panel_ink
    } else {
        theme.sidebar_muted
    };
    icons::paint(
        &painter,
        icon,
        pos2(rect.left() + 18.0, rect.center().y),
        17.0,
        if active { theme.panel_accent } else { color },
    );
    painter.text(
        pos2(rect.left() + 35.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::new(
            13.0,
            if active {
                theme::bold_family()
            } else {
                egui::FontFamily::Proportional
            },
        ),
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn mark_tile(ui: &mut Ui, theme: Theme, icon: Icon, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().rect_filled(rect, 7, theme.selected);
    icons::paint(
        ui.painter(),
        icon,
        rect.center(),
        size * 0.55,
        theme.panel_accent,
    );
}

fn record_tile(ui: &mut Ui, theme: Theme) {
    let (rect, _) = ui.allocate_exact_size(vec2(42.0, 42.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 9, theme.selected);
    let center = rect.center();
    let disc = theme::mix(theme.sidebar, theme.panel_accent, 0.25);
    painter.circle_filled(center, 15.5, disc);
    for radius in [9.5, 12.5] {
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(0.7_f32, theme::mix(disc, theme.panel_accent, 0.55)),
        );
    }
    painter.circle_filled(center, 6.2, theme.panel_accent);
    painter.circle_filled(center, 1.7, theme::contrast_color(theme.panel_accent));
}

fn accent_slider(
    ui: &mut Ui,
    theme: Theme,
    value: &mut f32,
    maximum: f32,
    enabled: bool,
    width: f32,
) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = width;
        ui.spacing_mut().slider_rail_height = 4.0;
        ui.visuals_mut().selection.bg_fill = theme.accent;
        ui.visuals_mut().extreme_bg_color = theme.border;
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_fill = theme.panel_ink;
        widgets.hovered.bg_fill = theme.panel_accent;
        widgets.active.bg_fill = theme.panel_accent;
        ui.add_enabled(
            enabled,
            egui::Slider::new(value, 0.0..=maximum)
                .show_value(false)
                .trailing_fill(true),
        )
    })
    .inner
}

fn panel_title(theme: Theme, value: impl Into<String>, size: f32) -> RichText {
    RichText::new(value)
        .font(FontId::new(size, theme::bold_family()))
        .color(theme.panel_ink)
}

fn secondary(theme: Theme, value: impl Into<String>) -> RichText {
    RichText::new(value).size(12.0).color(theme.panel_muted)
}

fn format_time(seconds: f32) -> String {
    let seconds = seconds as u64;
    let (hours, minutes, remaining) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{remaining:02}")
    } else {
        format!("{minutes}:{remaining:02}")
    }
}
