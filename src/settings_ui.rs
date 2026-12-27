use crate::{
    MixApp,
    icons::{self, Icon},
    language::Language,
    theme::{self, Appearance, Choice, PRESETS, Preset, Theme},
    update,
};
use eframe::egui::{
    self, Align, Align2, FontId, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, WidgetInfo, WidgetType, pos2, vec2,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Appearance,
    Playback,
    Downloads,
    General,
    Updates,
}

impl MixApp {
    pub fn settings_view(&mut self, ui: &mut Ui) {
        let lang = self.lang();
        let theme = self.theme;
        ui.label(theme.title(lang.text("Ayarlar", "Settings"), 30.0));
        ui.add_space(7.0);
        let width = ui.available_width();
        let tabs = [
            (
                Section::Appearance,
                Icon::Theme,
                lang.text("Görünüm", "Appearance"),
            ),
            (
                Section::Playback,
                Icon::Playback,
                lang.text("Oynatma", "Playback"),
            ),
            (
                Section::Downloads,
                Icon::Download,
                lang.text("İndirmeler", "Downloads"),
            ),
            (
                Section::General,
                Icon::Settings,
                lang.text("Genel", "General"),
            ),
            (
                Section::Updates,
                Icon::Refresh,
                lang.text("Güncellemeler", "Updates"),
            ),
        ];
        let columns = if width >= 680.0 { 5 } else { 3 };
        let tab_width = ((width - 6.0 * (columns - 1) as f32) / columns as f32).min(145.0);
        for row in tabs.chunks(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for &(section, icon, label) in row {
                    if tab(
                        ui,
                        theme,
                        icon,
                        label,
                        self.settings_section == section,
                        tab_width,
                    )
                    .clicked()
                    {
                        self.settings_section = section;
                    }
                }
            });
        }
        ui.add_space(5.0);
        self.status_row(ui);

        let section_id = match self.settings_section {
            Section::Appearance => "appearance",
            Section::Playback => "playback",
            Section::Downloads => "downloads",
            Section::General => "general",
            Section::Updates => "updates",
        };
        egui::ScrollArea::vertical()
            .id_salt(section_id)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(5.0);
                match self.settings_section {
                    Section::Appearance => self.appearance(ui),
                    Section::Playback => self.playback_settings(ui),
                    Section::Downloads => self.download_settings(ui),
                    Section::General => self.general_settings(ui),
                    Section::Updates => self.update_settings(ui),
                }
                ui.add_space(10.0);
            });
    }

    fn appearance(&mut self, ui: &mut Ui) {
        let theme = self.theme;
        let lang = self.lang();
        ui.label(theme.title(lang.text("Hazır temalar", "Theme presets"), 17.0));
        ui.add_space(3.0);
        let width = ui.available_width() - 7.0;
        let columns = if width >= 560.0 { 5 } else { 3 };
        let card_width = (width - 8.0 * (columns - 1) as f32) / columns as f32;
        let mut appearance = self.settings.appearance;
        for row in PRESETS.chunks(columns) {
            ui.horizontal(|ui| {
                for &preset in row {
                    let selected = preset.choice == appearance.choice;
                    if theme_card(ui, theme, preset, lang, selected, card_width).clicked() {
                        appearance.choice = preset.choice;
                    }
                }
            });
        }

        ui.add_space(13.0);
        ui.horizontal(|ui| {
            ui.label(theme.title(lang.text("Özel renkler", "Custom colors"), 17.0));
            if appearance.custom.is_some()
                && appearance.choice != Choice::Custom
                && ui
                    .small_button(lang.text("Özel temayı aç", "Use custom theme"))
                    .clicked()
            {
                appearance.choice = Choice::Custom;
            }
        });
        ui.add_space(2.0);
        let active = appearance.colors();
        let mut custom = active;
        let card_width = (width - 8.0) / 2.0;
        ui.horizontal(|ui| {
            color_card(
                ui,
                theme,
                lang.text("Vurgu", "Accent"),
                &mut custom.accent,
                card_width,
            );
            color_card(
                ui,
                theme,
                lang.text("Arka plan", "Background"),
                &mut custom.canvas,
                card_width,
            );
        });
        ui.horizontal(|ui| {
            color_card(
                ui,
                theme,
                lang.text("Paneller", "Panels"),
                &mut custom.surface,
                card_width,
            );
            color_card(
                ui,
                theme,
                lang.text("Yazı", "Text"),
                &mut custom.text,
                card_width,
            );
        });
        if custom != active {
            appearance.customize(custom);
        }
        if appearance != self.settings.appearance {
            self.set_appearance(appearance);
        }
    }

    fn playback_settings(&mut self, ui: &mut Ui) {
        let lang = self.lang();
        setting_card(
            ui,
            self.theme,
            Icon::Repeat,
            lang.text("Şarkı geçişi", "Crossfade"),
            lang.text(
                "Sıradaki parça başlarken sesi 5 saniye boyunca yumuşakça aktar.",
                "Blend into the next track over five seconds.",
            ),
            |ui| {
                let label = lang.text("5 saniyelik şarkı geçişi", "Five-second crossfade");
                if switch(ui, self.theme, label, self.settings.playback.crossfade).clicked() {
                    self.settings.playback.crossfade = !self.settings.playback.crossfade;
                    self.update_playback_options();
                }
            },
        );
    }

    fn download_settings(&mut self, ui: &mut Ui) {
        let lang = self.lang();
        let directory = self
            .download_directory()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| lang.text("Klasör seçilmedi", "No folder selected").into());
        setting_card(
            ui,
            self.theme,
            Icon::Download,
            lang.text("İndirme konumu", "Download location"),
            &directory,
            |ui| {
                let label = lang.text("İndirme konumunu seç", "Choose download location");
                if icons::button(
                    ui,
                    self.theme,
                    Icon::Folder,
                    label,
                    icons::ButtonStyle::Plain,
                    true,
                    40.0,
                )
                .clicked()
                {
                    self.choose_download_directory();
                }
            },
        );
    }

    fn general_settings(&mut self, ui: &mut Ui) {
        let lang = self.lang();
        setting_card(
            ui,
            self.theme,
            Icon::Language,
            lang.text("Uygulama dili", "App language"),
            lang.text(
                "Menüler, ayarlar ve düğme açıklamaları",
                "Menus, settings, and button tooltips",
            ),
            |ui| {
                let mut selected = lang;
                egui::ComboBox::from_id_salt("display-language")
                    .width(92.0)
                    .selected_text(lang.text("Türkçe", "English"))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut selected, Language::Tr, "Türkçe");
                        ui.selectable_value(&mut selected, Language::En, "English");
                    });
                if selected != lang {
                    self.set_language(selected);
                }
            },
        );
        #[cfg(windows)]
        setting_card(
            ui,
            self.theme,
            Icon::Sources,
            lang.text("Sistem tepsisi", "System tray"),
            lang.text(
                "Pencereyi kapatınca oynatmaya arka planda devam et.",
                "Keep playing in the background when the window closes.",
            ),
            |ui| {
                let label = lang.text("Kapatınca sistem tepsisine al", "Minimize to tray on close");
                if switch(ui, self.theme, label, self.settings.close_to_tray).clicked() {
                    self.settings.close_to_tray = !self.settings.close_to_tray;
                    self.save();
                }
            },
        );
    }

    fn set_appearance(&mut self, appearance: Appearance) {
        self.settings.appearance = appearance;
        self.theme = Theme::from(appearance.colors());
        self.theme.style(&self.context);
        self.schedule_save();
        self.context.request_repaint();
    }

    fn update_settings(&mut self, ui: &mut Ui) {
        let lang = self.lang();
        let theme = self.theme;
        setting_card(
            ui,
            theme,
            Icon::Refresh,
            lang.text("Uygulama sürümü", "App version"),
            update::CURRENT_VERSION,
            |ui| {
                if ui
                    .add_enabled(
                        !self.update_status.busy(),
                        egui::Button::new(lang.text("Güncellemeyi denetle", "Check for updates")),
                    )
                    .clicked()
                {
                    self.check_for_update();
                }
            },
        );

        let mut interval = self.settings.update_interval;
        setting_card(
            ui,
            theme,
            Icon::Refresh,
            lang.text("Denetleme aralığı", "Check interval"),
            lang.text(
                "Açılışta ve uygulama çalışırken seçtiğin aralıkta denetler.",
                "Checks at startup and at the selected interval while the app runs.",
            ),
            |ui| {
                egui::ComboBox::from_id_salt("update-check-interval")
                    .selected_text(interval.label(lang))
                    .show_ui(ui, |ui| {
                        for value in crate::library::UpdateInterval::ALL {
                            ui.selectable_value(&mut interval, value, value.label(lang));
                        }
                    });
            },
        );
        if interval != self.settings.update_interval {
            self.settings.update_interval = interval;
            self.schedule_update_check();
            self.save();
        }

        Frame::new().fill(theme.surface).corner_radius(12)
            .stroke(Stroke::new(1.0_f32, theme.border)).inner_margin(Margin::same(15))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.visuals_mut().override_text_color = Some(theme.panel_ink);
                ui.label(RichText::new(lang.text("GitHub deposu", "GitHub repository")).strong());
                if update::BUILTIN_REPOSITORY.is_some() {
                    ui.hyperlink_to(&self.update_repository, format!("https://github.com/{}/releases", self.update_repository));
                } else {
                    let hint = lang.text("kullanıcı/depo ya da GitHub bağlantısı", "owner/repo or a GitHub link");
                    if ui.add_enabled(
                        !self.update_status.busy(),
                        egui::TextEdit::singleline(&mut self.update_repository).hint_text(hint).desired_width(ui.available_width()),
                    ).changed() {
                        self.update_status = update::Status::Idle;
                        self.update_error = None;
                        #[cfg(windows)]
                        self.update_key_input.clear();
                    }
                }

                match &self.update_status {
                    update::Status::Idle if self.update_repository.is_empty() => {
                        ui.label(RichText::new(lang.text(
                            "Uygulamayı GitHub’da yayımladıktan sonra depo adresini buraya girebilirsin.",
                            "Enter the repository address here once the app is published on GitHub.",
                        )).color(theme.panel_muted));
                    }
                    update::Status::Idle => {}
                    update::Status::Checking => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(lang.text("Güncellemeler denetleniyor…", "Checking for updates…"));
                        });
                    }
                    update::Status::Current => {
                        ui.label(lang.text("Güncel sürümü kullanıyorsun.", "You’re using the latest version."));
                    }
                    update::Status::Available(release) => {
                        ui.label(RichText::new(format!("{} {} · {:.1} MB", lang.text("Yeni sürüm", "New version"), release.version, release.size as f64 / 1_000_000.0)).strong());
                        if let Some(repo) = update::Repository::parse(&self.update_repository) {
                            ui.hyperlink_to(
                                lang.text("Sürüm notlarını oku", "Read release notes"),
                                format!("https://github.com/{}/releases/latest", repo.name()),
                            );
                        }
                        #[cfg(windows)]
                        if ui.button(lang.text("İndir ve güncelle", "Download and install")).clicked() {
                            self.install_update(release.clone());
                        }
                    }
                    #[cfg(windows)]
                    update::Status::Downloading(release, bytes) => {
                        let fraction = bytes.load(std::sync::atomic::Ordering::Relaxed) as f32 / release.size as f32;
                        ui.add(egui::ProgressBar::new(fraction).text(lang.text("Güncelleme indiriliyor…", "Downloading update…")));
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
                    }
                    #[cfg(windows)]
                    update::Status::Installing => {
                        ui.label(lang.text("Güncelleme kuruluyor…", "Installing update…"));
                    }
                }
                if let Some(error) = &self.update_error {
                    ui.label(RichText::new(error).color(theme.error));
                }
                #[cfg(windows)]
                if let Some(repository) = update::Repository::parse(&self.update_repository) {
                    ui.separator();
                    self.private_update_access(ui, &repository);
                }
            });
    }

    #[cfg(windows)]
    fn private_update_access(&mut self, ui: &mut Ui, repository: &update::Repository) {
        let lang = self.lang();
        let expanded = egui::CollapsingHeader::new(
            lang.text("Özel depo erişimi", "Private repository access"),
        )
        .id_salt("private-update-access");
        expanded.show(ui, |ui| {
            ui.label(lang.text(
                "Yalnızca bu depoyu seçip Contents iznini Read-only olarak ayarla.",
                "Select only this repository and set Contents permission to Read-only.",
            ));
            ui.hyperlink_to(
                lang.text("GitHub’da erişim anahtarı oluştur", "Create a GitHub access token"),
                "https://github.com/settings/personal-access-tokens/new?name=Drive%20Player&contents=read",
            );
            ui.add_enabled_ui(!self.update_status.busy(), |ui| {
                let editor = ui.add(
                    egui::TextEdit::singleline(&mut self.update_key_input)
                        .password(true)
                        .id_salt(repository.name())
                        .hint_text(lang.text("GitHub erişim anahtarı", "GitHub access token"))
                        .desired_width(ui.available_width()),
                );
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.update_key_input.trim().is_empty(), egui::Button::new(lang.text("Kaydet ve denetle", "Save and check"))).clicked() {
                        let value = std::mem::take(&mut self.update_key_input);
                        egui::TextEdit::store_state(ui.ctx(), editor.id, egui::text_edit::TextEditState::default());
                        match update::save_key(repository, &value, lang) {
                            Ok(()) => self.check_for_update(),
                            Err(error) => self.update_error = Some(error.to_string()),
                        }
                    }
                    if ui.button(lang.text("Anahtarı kaldır", "Remove token")).clicked() {
                        match update::remove_key(repository, lang) {
                            Ok(()) => {
                                self.update_status = update::Status::Idle;
                                self.update_error = None;
                                self.update_key_input.clear();
                                egui::TextEdit::store_state(ui.ctx(), editor.id, egui::text_edit::TextEditState::default());
                            }
                            Err(error) => self.update_error = Some(error.to_string()),
                        }
                    }
                });
            });
        });
    }
}

fn tab(
    ui: &mut Ui,
    theme: Theme,
    icon: Icon,
    label: &str,
    selected: bool,
    width: f32,
) -> egui::Response {
    let response = ui.allocate_response(vec2(width, 38.0), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label));
    let rect = response.rect;
    let painter = ui.painter_at(rect);
    if selected || response.hovered() || response.has_focus() {
        painter.rect_filled(
            rect,
            9,
            if selected {
                theme.selected
            } else {
                theme.hover
            },
        );
    }
    let color = if selected {
        theme.selected_ink
    } else if response.hovered() || response.has_focus() {
        theme.panel_ink
    } else {
        theme.muted
    };
    icons::paint(
        &painter,
        icon,
        pos2(rect.left() + 20.0, rect.center().y),
        16.0,
        color,
    );
    painter.text(
        pos2(rect.left() + 35.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(13.0, theme::bold_family()),
        color,
    );
    response
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn theme_card(
    ui: &mut Ui,
    active: Theme,
    preset: Preset,
    lang: Language,
    selected: bool,
    width: f32,
) -> egui::Response {
    let label = preset.label(lang);
    let response = ui.allocate_response(vec2(width, 77.0), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label));
    let rect = response.rect;
    let painter = ui.painter_at(rect);
    let outline = if selected {
        active.panel_accent
    } else if response.hovered() || response.has_focus() {
        active.panel_muted
    } else {
        active.border
    };
    painter.rect(
        rect,
        9,
        active.surface,
        Stroke::new(if selected { 1.5_f32 } else { 1.0_f32 }, outline),
        StrokeKind::Inside,
    );

    let palette = Theme::from(preset.colors);
    let preview = Rect::from_min_max(
        rect.min + vec2(7.0, 7.0),
        pos2(rect.right() - 7.0, rect.top() + 49.0),
    );
    painter.rect_filled(preview, 5, palette.canvas);
    let sidebar = Rect::from_min_size(
        preview.min + vec2(3.0, 3.0),
        vec2(preview.width() * 0.23, preview.height() - 6.0),
    );
    painter.rect_filled(sidebar, 3, palette.surface);
    let content_left = sidebar.right() + 5.0;
    let center = (content_left + preview.right()) / 2.0;
    painter.rect_filled(
        Rect::from_min_size(
            pos2(content_left, preview.top() + 6.0),
            vec2(preview.width() * 0.34, 3.0),
        ),
        1,
        palette.ink,
    );
    painter.rect_filled(
        Rect::from_min_size(
            pos2(content_left, preview.top() + 13.0),
            vec2(preview.width() * 0.47, 3.0),
        ),
        1,
        palette.border,
    );
    painter.rect_filled(
        Rect::from_min_size(
            pos2(content_left, preview.bottom() - 7.0),
            vec2((preview.right() - content_left - 5.0).max(1.0), 2.0),
        ),
        1,
        palette.border,
    );
    painter.circle_filled(pos2(center, preview.bottom() - 15.0), 4.8, palette.accent);
    if selected {
        let check = pos2(preview.right() - 8.0, preview.top() + 8.0);
        painter.circle_filled(check, 6.5, active.panel_accent);
        icons::paint(
            &painter,
            Icon::Check,
            check,
            10.0,
            theme::contrast_color(active.panel_accent),
        );
    }
    let font = FontId::new(
        12.8,
        if selected {
            theme::bold_family()
        } else {
            egui::FontFamily::Proportional
        },
    );
    painter.text(
        pos2(rect.left() + 9.0, rect.bottom() - 13.0),
        Align2::LEFT_CENTER,
        label,
        font,
        active.panel_ink,
    );
    response
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn color_card(ui: &mut Ui, theme: Theme, label: &str, value: &mut [u8; 3], width: f32) {
    ui.push_id(label, |ui| {
        ui.allocate_ui_with_layout(vec2(width, 49.0), Layout::top_down(Align::Min), |ui| {
            Frame::new()
                .fill(theme.surface)
                .corner_radius(9)
                .stroke(Stroke::new(1.0_f32, theme.border))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 31.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.scope(|ui| {
                                ui.spacing_mut().interact_size = vec2(34.0, 25.0);
                                let swatch = ui
                                    .color_edit_button_srgb(value)
                                    .on_hover_text(label)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().rect_stroke(
                                    swatch.rect.shrink(1.0),
                                    4,
                                    Stroke::new(1.0_f32, theme.panel_muted),
                                    StrokeKind::Inside,
                                );
                            });
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(RichText::new(label).size(13.0).color(theme.panel_ink));
                                let [r, g, b] = *value;
                                ui.label(
                                    RichText::new(format!("#{r:02X}{g:02X}{b:02X}"))
                                        .size(10.0)
                                        .monospace()
                                        .color(theme.panel_muted),
                                );
                            });
                        },
                    );
                });
        });
    });
}

fn setting_card(
    ui: &mut Ui,
    theme: Theme,
    icon: Icon,
    title: &str,
    detail: &str,
    controls: impl FnOnce(&mut Ui),
) {
    Frame::new()
        .fill(theme.surface)
        .corner_radius(12)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .inner_margin(Margin::same(15))
        .show(ui, |ui| {
            ui.visuals_mut().override_text_color = Some(theme.panel_ink);
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 44.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    controls(ui);
                    ui.add_space(5.0);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let (square, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                        ui.painter().rect_filled(square, 10, theme.selected);
                        icons::paint(
                            ui.painter(),
                            icon,
                            square.center(),
                            21.0,
                            theme.panel_accent,
                        );
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.add(
                                egui::Label::new(
                                    RichText::new(title)
                                        .font(FontId::new(15.0, theme::bold_family()))
                                        .color(theme.panel_ink),
                                )
                                .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(detail).size(12.0).color(theme.panel_muted),
                                )
                                .truncate(),
                            )
                            .on_hover_text(detail);
                        });
                    });
                },
            );
        });
}

fn switch(ui: &mut Ui, theme: Theme, label: &str, on: bool) -> egui::Response {
    let response = ui.allocate_response(vec2(40.0, 24.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
    let rect = response.rect.shrink(1.0);
    let fill = if on { theme.accent } else { theme.hover };
    let outline = if response.hovered() || response.has_focus() {
        theme.panel_accent
    } else {
        theme.border
    };
    let x = if on {
        rect.right() - 11.0
    } else {
        rect.left() + 11.0
    };
    ui.painter().rect(
        rect,
        11,
        fill,
        Stroke::new(1.0_f32, outline),
        StrokeKind::Inside,
    );
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 7.2, theme::contrast_color(fill));
    response
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
