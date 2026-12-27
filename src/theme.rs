use crate::language::Language;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    #[default]
    Violet,
    Oled,
    Graphite,
    Ocean,
    Forest,
    Ember,
    Mulberry,
    Slate,
    Frost,
    Porcelain,
    Linen,
    Custom,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Colors {
    pub canvas: [u8; 3],
    pub surface: [u8; 3],
    pub accent: [u8; 3],
    pub text: [u8; 3],
}

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Appearance {
    pub choice: Choice,
    pub custom: Option<Colors>,
}

impl Appearance {
    pub fn colors(self) -> Colors {
        if self.choice == Choice::Custom {
            return self.custom.unwrap_or(PRESETS[0].colors);
        }
        PRESETS
            .iter()
            .find(|preset| preset.choice == self.choice)
            .unwrap_or(&PRESETS[0])
            .colors
    }

    pub fn customize(&mut self, colors: Colors) {
        self.custom = Some(colors);
        self.choice = Choice::Custom;
    }
}

#[derive(Clone, Copy)]
pub struct Preset {
    pub choice: Choice,
    tr: &'static str,
    en: &'static str,
    pub colors: Colors,
}

impl Preset {
    pub fn label(self, lang: Language) -> &'static str {
        lang.text(self.tr, self.en)
    }
}

const fn rgb(value: u32) -> [u8; 3] {
    [(value >> 16) as u8, (value >> 8) as u8, value as u8]
}

const fn preset(
    choice: Choice,
    tr: &'static str,
    en: &'static str,
    canvas: u32,
    surface: u32,
    accent: u32,
    text: u32,
) -> Preset {
    Preset {
        choice,
        tr,
        en,
        colors: Colors {
            canvas: rgb(canvas),
            surface: rgb(surface),
            accent: rgb(accent),
            text: rgb(text),
        },
    }
}

pub const PRESETS: [Preset; 11] = [
    preset(
        Choice::Violet,
        "Mor Gece",
        "Violet Night",
        0x15141e,
        0x201e2c,
        0xc3a8ff,
        0xf4efff,
    ),
    preset(
        Choice::Graphite,
        "Grafit",
        "Graphite",
        0x151719,
        0x212428,
        0xc4ced6,
        0xeff3f6,
    ),
    preset(
        Choice::Ocean,
        "Okyanus",
        "Ocean",
        0x111a2a,
        0x19283d,
        0x81b8ff,
        0xebf4ff,
    ),
    preset(
        Choice::Oled,
        "OLED Siyah",
        "OLED Black",
        0x000000,
        0x000000,
        0x63f5cb,
        0xf5f8fa,
    ),
    preset(
        Choice::Forest,
        "Orman",
        "Forest",
        0x111e18,
        0x1b2c23,
        0x87d7a2,
        0xe6f7e9,
    ),
    preset(
        Choice::Ember,
        "Kehribar",
        "Amber",
        0x231a13,
        0x30241b,
        0xffba70,
        0xfff0df,
    ),
    preset(
        Choice::Mulberry,
        "Bordo",
        "Mulberry",
        0x221522,
        0x302032,
        0xff8ea9,
        0xffedf4,
    ),
    preset(
        Choice::Slate,
        "Arduvaz",
        "Slate",
        0x171d26,
        0x222c3a,
        0x91ddd8,
        0xebf8f8,
    ),
    preset(
        Choice::Frost,
        "Buz",
        "Frost",
        0xeaf1f7,
        0xfafcff,
        0x2865ae,
        0x192b43,
    ),
    preset(
        Choice::Porcelain,
        "Porselen",
        "Porcelain",
        0xf3eef8,
        0xfffcff,
        0x7949af,
        0x30233e,
    ),
    preset(
        Choice::Linen,
        "Keten",
        "Linen",
        0xf0ebe2,
        0xfffbf4,
        0xa85336,
        0x392718,
    ),
];

#[derive(Clone, Copy)]
pub struct Theme {
    pub canvas: Color32,
    pub surface: Color32,
    pub sidebar: Color32,
    pub sidebar_ink: Color32,
    pub sidebar_muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub panel_ink: Color32,
    pub panel_muted: Color32,
    pub panel_accent: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub selected_ink: Color32,
    pub error: Color32,
}

impl From<Colors> for Theme {
    fn from(colors: Colors) -> Self {
        let canvas = color(colors.canvas);
        let surface = color(colors.surface);
        let accent = color(colors.accent);
        let text = color(colors.text);
        let sidebar = mix(surface, canvas, 0.35);
        let sidebar_ink = readable(text, sidebar, 4.5);
        let ink = readable(text, canvas, 4.5);
        let panel_ink = readable(text, surface, 4.5);
        let selected = mix(surface, accent, 0.16);
        Self {
            canvas,
            surface,
            sidebar,
            sidebar_ink,
            sidebar_muted: readable(mix(sidebar_ink, sidebar, 0.38), sidebar, 4.5),
            accent,
            on_accent: contrast_color(accent),
            ink,
            muted: readable(mix(ink, canvas, 0.37), canvas, 4.5),
            panel_ink,
            panel_muted: readable(mix(panel_ink, surface, 0.38), surface, 4.5),
            panel_accent: readable(accent, surface, 3.5),
            border: mix(surface, panel_ink, 0.15),
            hover: mix(surface, panel_ink, 0.09),
            selected,
            selected_ink: readable(text, selected, 4.5),
            error: readable(Color32::from_rgb(239, 118, 135), surface, 4.5),
        }
    }
}

impl Theme {
    pub fn title(self, text: impl Into<String>, size: f32) -> egui::RichText {
        egui::RichText::new(text)
            .font(FontId::new(size, bold_family()))
            .color(self.ink)
    }

    pub fn style(self, context: &egui::Context) {
        let mut style = (*context.style()).clone();
        style.visuals = if luminance(self.canvas) < 0.35 {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        let visuals = &mut style.visuals;
        visuals.override_text_color = Some(self.ink);
        visuals.panel_fill = self.canvas;
        visuals.window_fill = self.surface;
        visuals.window_stroke = Stroke::new(1.0_f32, self.border);
        visuals.window_corner_radius = CornerRadius::same(12);
        visuals.extreme_bg_color = mix(self.canvas, self.ink, 0.045);
        visuals.faint_bg_color = self.hover;
        visuals.hyperlink_color = readable(self.accent, self.canvas, 4.5);
        visuals.error_fg_color = self.error;
        visuals.selection.bg_fill = self.selected;
        visuals.selection.stroke = Stroke::new(1.0_f32, self.panel_ink);
        for widget in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = CornerRadius::same(7);
            widget.bg_stroke = Stroke::new(1.0_f32, self.border);
            widget.fg_stroke.color = self.panel_ink;
        }
        let inactive = &mut visuals.widgets.inactive;
        inactive.bg_fill = self.surface;
        inactive.weak_bg_fill = self.surface;
        let hovered = &mut visuals.widgets.hovered;
        hovered.bg_fill = self.hover;
        hovered.weak_bg_fill = self.hover;
        hovered.bg_stroke.color = self.panel_accent;
        let active = &mut visuals.widgets.active;
        active.bg_fill = self.selected;
        active.weak_bg_fill = self.selected;
        active.bg_stroke.color = self.panel_accent;
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        context.set_style(style);
    }
}

pub fn load_fonts(context: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "dm-sans".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/DMSans_400Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "dm-sans-bold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/DMSans_700Bold.ttf"
        ))),
    );
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "dm-sans".into());
    let mut bold = proportional.clone();
    bold.insert(0, "dm-sans-bold".into());
    fonts.families.insert(bold_family(), bold);
    context.set_fonts(fonts);
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("dm-sans-bold".into())
}

pub fn mix(base: Color32, top: Color32, weight: f32) -> Color32 {
    let channel = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * weight).round() as u8;
    Color32::from_rgb(
        channel(base.r(), top.r()),
        channel(base.g(), top.g()),
        channel(base.b(), top.b()),
    )
}

pub fn color(color: [u8; 3]) -> Color32 {
    Color32::from_rgb(color[0], color[1], color[2])
}

fn luminance(color: Color32) -> f32 {
    let linear = |value: u8| {
        let scaled = f32::from(value) / 255.0;
        if scaled <= 0.04045 {
            scaled / 12.92
        } else {
            ((scaled + 0.055) / 1.055).powf(2.4)
        }
    };
    linear(color.r()) * 0.2126 + linear(color.g()) * 0.7152 + linear(color.b()) * 0.0722
}

fn contrast(first: Color32, second: Color32) -> f32 {
    let a = luminance(first) + 0.05;
    let b = luminance(second) + 0.05;
    a.max(b) / a.min(b)
}

pub fn contrast_color(background: Color32) -> Color32 {
    if contrast(background, Color32::WHITE) >= contrast(background, Color32::BLACK) {
        Color32::WHITE
    } else {
        Color32::BLACK
    }
}

fn readable(foreground: Color32, background: Color32, minimum: f32) -> Color32 {
    if contrast(foreground, background) >= minimum {
        return foreground;
    }
    let end = contrast_color(background);
    for step in 1..8 {
        let tinted = mix(foreground, end, (step as f32) / 8.0);
        if contrast(tinted, background) >= minimum {
            return tinted;
        }
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oled_preserves_black_and_readable_controls() {
        let theme = Theme::from(Appearance { choice: Choice::Oled, custom: None }.colors());
        assert_eq!(theme.canvas, Color32::BLACK);
        assert_eq!(theme.surface, Color32::BLACK);
        assert!(contrast(theme.panel_muted, theme.surface) >= 4.5);
        assert!(contrast(theme.panel_accent, theme.surface) >= 4.5);
    }

    #[test]
    fn presets_are_distinct_and_custom_colors_survive_switching() {
        assert_eq!(PRESETS.len(), 11);
        for (index, preset) in PRESETS.iter().enumerate() {
            assert!(
                !PRESETS[..index]
                    .iter()
                    .any(|other| other.choice == preset.choice || other.colors == preset.colors)
            );
            let theme = Theme::from(preset.colors);
            assert!(contrast(theme.ink, theme.canvas) >= 4.5);
            assert!(contrast(theme.panel_ink, theme.surface) >= 4.5);
            assert!(contrast(theme.on_accent, theme.accent) >= 4.5);
        }
        let mut settings = Appearance::default();
        let mut custom = settings.colors();
        custom.accent = [230, 128, 74];
        settings.customize(custom);
        settings.choice = Choice::Ocean;
        assert_eq!(settings.colors(), PRESETS[2].colors);
        settings.choice = Choice::Custom;
        assert_eq!(settings.colors(), custom);
    }
}
