use crate::theme::{Theme, contrast_color, mix};
use eframe::egui::{
    self, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, WidgetInfo, WidgetType, pos2,
    vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Mark,
    Home,
    Library,
    Heart,
    HeartFilled,
    Queue,
    Sources,
    Settings,
    Theme,
    Playback,
    Language,
    Folder,
    AddFolder,
    Remove,
    ArrowRight,
    External,
    Refresh,
    Search,
    Close,
    Download,
    Upload,
    Grip,
    Check,
    Play,
    Pause,
    Stop,
    Previous,
    Next,
    Shuffle,
    Repeat,
    RepeatOff,
    RepeatOne,
    Volume,
    Muted,
    Music,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Plain,
    Toggle(bool),
    Primary,
    Completed,
}

pub fn button(
    ui: &mut Ui,
    theme: Theme,
    icon: Icon,
    label: &str,
    style: ButtonStyle,
    enabled: bool,
    size: f32,
) -> Response {
    let response = ui.allocate_response(
        vec2(size, size),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| match style {
        ButtonStyle::Toggle(active) => {
            WidgetInfo::selected(WidgetType::Checkbox, enabled, active, label)
        }
        _ => WidgetInfo::labeled(WidgetType::Button, enabled, label),
    });
    let painter = ui.painter();
    let hovered = enabled && (response.hovered() || response.has_focus());
    let pressed = enabled && response.is_pointer_button_down_on();
    let fg = match style {
        ButtonStyle::Primary => {
            let fill = if enabled { theme.accent } else { theme.hover };
            let fill = if pressed {
                mix(fill, theme.surface, 0.30)
            } else {
                fill
            };
            if hovered {
                painter.circle_stroke(
                    response.rect.center(),
                    size * 0.49,
                    Stroke::new(1.0_f32, theme.panel_accent),
                );
            }
            painter.circle_filled(response.rect.center(), size * 0.43, fill);
            contrast_color(fill)
        }
        ButtonStyle::Completed => {
            let fill = mix(theme.panel_accent, Color32::BLACK, 0.38);
            painter.rect_filled(response.rect.shrink(3.0), 7, fill);
            Color32::WHITE
        }
        ButtonStyle::Toggle(true) if icon == Icon::HeartFilled => {
            let fill = if contrast_color(theme.selected) == Color32::WHITE {
                theme.selected
            } else {
                mix(theme.panel_accent, Color32::BLACK, 0.38)
            };
            painter.rect_filled(response.rect.shrink(1.0), 8, fill);
            Color32::WHITE
        }
        ButtonStyle::Toggle(true) if matches!(icon, Icon::Shuffle | Icon::Repeat | Icon::RepeatOne) => {
            let fill = if pressed {
                mix(theme.panel_accent, theme.surface, 0.25)
            } else {
                theme.panel_accent
            };
            painter.rect_filled(response.rect.shrink(1.0), 8, fill);
            contrast_color(fill)
        }
        ButtonStyle::Toggle(active) => {
            if active || hovered {
                painter.rect_filled(
                    response.rect.shrink(1.0),
                    8,
                    if active { theme.selected } else { theme.hover },
                );
            }
            if active {
                painter.circle_filled(
                    pos2(response.rect.center().x, response.rect.bottom() - 3.0),
                    1.45,
                    theme.panel_accent,
                );
                contrast_color(theme.selected)
            } else if icon == Icon::Heart {
                contrast_color(if hovered { theme.hover } else { theme.surface })
            } else {
                theme.panel_muted
            }
        }
        ButtonStyle::Plain => {
            if hovered {
                painter.rect_filled(response.rect.shrink(1.0), 8, theme.hover);
            }
            theme.panel_muted
        }
    };
    let fg = if enabled || style == ButtonStyle::Completed {
        fg
    } else {
        mix(fg, theme.surface, 0.53)
    };
    let scale = if style == ButtonStyle::Primary {
        size * 0.46
    } else if matches!(icon, Icon::Shuffle | Icon::RepeatOff | Icon::Repeat | Icon::RepeatOne) {
        size.min(38.0) * 0.70
    } else {
        size.min(38.0) * 0.54
    };
    let center = response.rect.center()
        + if icon == Icon::Play {
            vec2(0.75, 0.0)
        } else {
            vec2(0.0, 0.0)
        };
    paint(painter, icon, center, scale, fg);
    let response = response.on_hover_text(label);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn paint(painter: &egui::Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let x = size / 24.0;
    let point = |a, b| center + vec2((a - 12.0) * x, (b - 12.0) * x);
    let stroke = Stroke::new((x * 2.0).max(1.25), color);
    let path = |coords: &[(f32, f32)]| {
        painter.add(Shape::line(
            coords.iter().map(|&(a, b)| point(a, b)).collect(),
            stroke,
        ));
    };
    let polygon = |coords: &[(f32, f32)]| {
        painter.add(Shape::convex_polygon(
            coords.iter().map(|&(a, b)| point(a, b)).collect(),
            color,
            Stroke::NONE,
        ));
    };
    let line = |a, b, c, d| {
        painter.line_segment([point(a, b), point(c, d)], stroke);
    };
    let rect = |a, b, c, d| Rect::from_min_max(point(a, b), point(c, d));
    let fill_round = |bounds, rounding| {
        painter.rect_filled(bounds, rounding, color);
    };

    match icon {
        Icon::Mark => {
            for (column, (top, bottom)) in [
                (8.0, 16.0),
                (4.0, 20.0),
                (1.5, 22.5),
                (6.0, 18.0),
                (9.0, 15.0),
            ]
            .into_iter()
            .enumerate()
            {
                let bx = 3.0 + column as f32 * 4.5;
                painter.line_segment(
                    [point(bx, top), point(bx, bottom)],
                    Stroke::new((2.2 * x).max(1.4), color),
                );
            }
        }
        Icon::Home => {
            path(&[(3.0, 10.0), (12.0, 3.0), (21.0, 10.0)]);
            path(&[
                (5.0, 9.0),
                (5.0, 21.0),
                (10.0, 21.0),
                (10.0, 15.0),
                (14.0, 15.0),
                (14.0, 21.0),
                (19.0, 21.0),
                (19.0, 9.0),
            ]);
        }
        Icon::Library => {
            fill_round(rect(4.0, 4.0, 6.7, 20.0), 1);
            fill_round(rect(9.0, 4.0, 11.7, 20.0), 1);
            path(&[(15.0, 4.0), (20.5, 19.5)]);
        }
        Icon::Heart | Icon::HeartFilled => {
            let outline = [
                (12.0, 21.4),
                (4.5, 14.7),
                (2.7, 12.0),
                (2.7, 8.7),
                (4.4, 6.0),
                (7.0, 5.1),
                (9.5, 5.7),
                (12.0, 8.0),
                (14.5, 5.7),
                (17.0, 5.1),
                (19.6, 6.0),
                (21.3, 8.7),
                (21.3, 12.0),
                (19.5, 14.7),
                (12.0, 21.4),
            ];
            if icon == Icon::HeartFilled {
                let mut mesh = egui::epaint::Mesh::default();
                mesh.colored_vertex(point(12.0, 12.0), color);
                for &(a, b) in &outline {
                    mesh.colored_vertex(point(a, b), color);
                }
                for index in 1..outline.len() as u32 {
                    mesh.add_triangle(0, index, index + 1);
                }
                painter.add(Shape::mesh(mesh));
            }
            path(&outline);
        }
        Icon::Queue => {
            line(4.0, 6.0, 20.5, 6.0);
            line(4.0, 11.5, 20.5, 11.5);
            line(10.0, 17.0, 20.5, 17.0);
            polygon(&[(4.0, 14.5), (4.0, 20.0), (8.0, 17.2)]);
        }
        Icon::Sources => {
            path(&[
                (7.0, 16.0),
                (5.0, 18.0),
                (4.0, 18.0),
                (2.5, 16.5),
                (2.5, 15.0),
                (7.0, 10.5),
                (9.0, 9.5),
                (11.0, 10.5),
            ]);
            path(&[
                (17.0, 8.0),
                (19.0, 6.0),
                (20.0, 6.0),
                (21.5, 7.5),
                (21.5, 9.0),
                (17.0, 13.5),
                (15.0, 14.5),
                (13.0, 13.5),
            ]);
            line(8.0, 16.0, 16.0, 8.0);
        }
        Icon::Settings => {
            for (y, knob) in [(5.0, 8.0), (12.0, 16.0), (19.0, 11.0)] {
                line(3.0, y, 21.0, y);
                painter.circle_filled(point(knob, y), (2.45 * x).max(1.55), color);
            }
        }
        Icon::Theme => {
            painter.circle_stroke(center, 8.0 * x, stroke);
            painter.add(Shape::convex_polygon(
                (0..=12)
                    .map(|i| {
                        let angle = (-90.0 + 15.0 * i as f32).to_radians();
                        center + vec2(angle.cos(), angle.sin()) * (8.0 * x)
                    })
                    .collect(),
                color,
                Stroke::NONE,
            ));
        }
        Icon::Playback => {
            painter.circle_stroke(center, 9.0 * x, stroke);
            polygon(&[(9.5, 8.0), (9.5, 16.0), (16.0, 12.0)]);
        }
        Icon::Language => {
            painter.circle_stroke(center, 9.0 * x, stroke);
            line(3.5, 12.0, 20.5, 12.0);
            path(&[
                (12.0, 3.0),
                (8.7, 7.0),
                (7.8, 12.0),
                (8.7, 17.0),
                (12.0, 21.0),
                (15.3, 17.0),
                (16.2, 12.0),
                (15.3, 7.0),
                (12.0, 3.0),
            ]);
        }
        Icon::Folder | Icon::AddFolder => {
            path(&[
                (3.0, 19.2),
                (3.0, 5.7),
                (10.0, 5.7),
                (12.0, 8.1),
                (21.0, 8.1),
                (21.0, 19.2),
                (3.0, 19.2),
            ]);
            if icon == Icon::AddFolder {
                line(9.0, 13.5, 15.5, 13.5);
                line(12.25, 10.5, 12.25, 16.5);
            }
        }
        Icon::Remove => {
            painter.circle_stroke(center, 8.5 * x, stroke);
            line(8.0, 12.0, 16.0, 12.0);
        }
        Icon::ArrowRight => {
            line(4.0, 12.0, 20.0, 12.0);
            path(&[(14.0, 6.0), (20.0, 12.0), (14.0, 18.0)]);
        }
        Icon::External => {
            path(&[
                (11.0, 5.0),
                (4.0, 5.0),
                (4.0, 20.0),
                (19.0, 20.0),
                (19.0, 13.0),
            ]);
            path(&[(14.0, 4.0), (20.0, 4.0), (20.0, 10.0)]);
            line(10.5, 13.5, 20.0, 4.0);
        }
        Icon::Refresh => {
            path(&[
                (20.0, 9.0),
                (18.5, 6.0),
                (15.5, 4.0),
                (11.4, 3.7),
                (7.4, 4.9),
                (4.5, 8.0),
            ]);
            path(&[(20.2, 4.0), (20.2, 9.0), (15.1, 9.0)]);
            path(&[
                (4.0, 15.0),
                (5.5, 18.0),
                (8.5, 20.0),
                (12.6, 20.3),
                (16.6, 19.1),
                (19.5, 16.0),
            ]);
            path(&[(3.8, 20.0), (3.8, 15.0), (8.9, 15.0)]);
        }
        Icon::Search => {
            painter.circle_stroke(point(10.4, 10.3), 5.8 * x, stroke);
            line(14.7, 14.6, 20.2, 20.1);
        }
        Icon::Close => {
            line(6.0, 6.0, 18.0, 18.0);
            line(18.0, 6.0, 6.0, 18.0);
        }
        Icon::Grip => {
            for y in [6.0, 12.0, 18.0] {
                painter.circle_filled(point(9.0, y), 1.5 * x, color);
                painter.circle_filled(point(15.0, y), 1.5 * x, color);
            }
        }
        Icon::Upload => {
            line(12.0, 16.0, 12.0, 3.0);
            path(&[(7.0, 8.0), (12.0, 3.0), (17.0, 8.0)]);
            path(&[(4.0, 15.0), (4.0, 20.0), (20.0, 20.0), (20.0, 15.0)]);
        }
        Icon::Download => {
            line(12.0, 3.5, 12.0, 14.9);
            path(&[(7.8, 11.0), (12.0, 15.2), (16.2, 11.0)]);
            path(&[(4.0, 15.5), (4.0, 20.3), (20.0, 20.3), (20.0, 15.5)]);
        }
        Icon::Check => {
            path(&[(4.5, 12.3), (9.5, 17.3), (20.0, 6.8)]);
        }
        Icon::Play => {
            polygon(&[(6.0, 3.8), (20.2, 12.0), (6.0, 20.2)]);
        }
        Icon::Pause => {
            fill_round(rect(6.2, 4.3, 10.0, 19.7), 1);
            fill_round(rect(14.0, 4.3, 17.8, 19.7), 1);
        }
        Icon::Stop => {
            fill_round(rect(5.5, 5.5, 18.5, 18.5), 2);
        }
        Icon::Previous => {
            fill_round(rect(4.2, 5.2, 6.8, 18.8), 1);
            polygon(&[(7.9, 12.0), (19.5, 5.2), (19.5, 18.8)]);
        }
        Icon::Next => {
            fill_round(rect(17.2, 5.2, 19.8, 18.8), 1);
            polygon(&[(4.5, 5.2), (16.1, 12.0), (4.5, 18.8)]);
        }
        Icon::Shuffle => {
            path(&[(3.0, 6.0), (6.7, 6.0), (10.0, 9.1)]);
            path(&[(3.0, 18.0), (6.7, 18.0), (16.9, 6.0), (21.0, 6.0)]);
            path(&[(17.8, 2.9), (21.0, 6.0), (17.8, 9.1)]);
            path(&[(14.0, 14.9), (16.9, 18.0), (21.0, 18.0)]);
            path(&[(17.8, 14.9), (21.0, 18.0), (17.8, 21.1)]);
        }
        Icon::RepeatOff | Icon::Repeat | Icon::RepeatOne => {
            path(&[(4.0, 10.0), (4.0, 8.0), (6.0, 6.0), (20.1, 6.0)]);
            path(&[(17.2, 3.0), (20.3, 6.0), (17.2, 9.0)]);
            path(&[(20.0, 14.0), (20.0, 16.0), (18.0, 18.0), (3.9, 18.0)]);
            path(&[(6.8, 15.0), (3.7, 18.0), (6.8, 21.0)]);
            if icon == Icon::RepeatOne {
                path(&[(9.8, 10.7), (12.3, 9.0), (12.3, 15.0)]);
                path(&[(10.3, 15.0), (14.3, 15.0)]);
            } else if icon == Icon::RepeatOff {
                path(&[(3.0, 2.5), (21.0, 21.5)]);
            }
        }
        Icon::Volume | Icon::Muted => {
            path(&[
                (2.5, 9.2),
                (6.0, 9.2),
                (10.8, 5.0),
                (10.8, 19.0),
                (6.0, 14.8),
                (2.5, 14.8),
                (2.5, 9.2),
            ]);
            if icon == Icon::Volume {
                path(&[
                    (14.5, 8.1),
                    (16.2, 9.8),
                    (16.7, 12.0),
                    (16.2, 14.2),
                    (14.5, 15.9),
                ]);
                path(&[
                    (18.0, 5.0),
                    (20.5, 8.0),
                    (21.4, 12.0),
                    (20.5, 16.0),
                    (18.0, 19.0),
                ]);
            } else {
                line(15.0, 9.0, 21.0, 15.0);
                line(21.0, 9.0, 15.0, 15.0);
            }
        }
        Icon::Music => {
            path(&[(9.0, 17.0), (9.0, 5.8), (19.2, 3.7), (19.2, 14.8)]);
            painter.circle_filled(point(6.2, 17.9), 3.05 * x, color);
            painter.circle_filled(point(16.3, 15.9), 3.05 * x, color);
        }
    }
}
