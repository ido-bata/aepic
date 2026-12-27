//! Shared AE-style panel controls.

use std::fmt::Display;

use aepic_core::LabelId;
use cpui::{Color, Font, Rect, Response, Ui};

use crate::host_settings::{color, ThemeSnapshot};

pub fn screen_heading(ui: &mut Ui<'_>, title: impl Display) {
    ui.text(title.to_string()).font_medium();
}

pub fn section_heading(ui: &mut Ui<'_>, title: impl Display) {
    ui.text(title.to_string()).text_sm().muted();
}

/// Compact, single-line row. A selected row remains selected on hover.
pub fn list_row<'a>(
    ui: &mut Ui<'a>,
    snapshot: &ThemeSnapshot,
    selected: bool,
    contents: impl FnOnce(&mut Ui<'a>),
) {
    let colors = snapshot.colors;
    let (base, hover) = if selected {
        (colors.selection, colors.selected_hover)
    } else {
        (colors.background, colors.muted)
    };
    ui.row()
        .w_fill()
        .h(f32::from(snapshot.metrics.row_height))
        .px(f32::from(snapshot.metrics.spacing))
        .gap(6)
        .items_center()
        .bg(color(base))
        .hover(|style| style.bg(color(hover)))
        .children(contents);
}

/// A reference-color label slot. The number identifies the slot, including
/// zero (None), independent of any user-customized host colors.
pub fn label_chip(
    ui: &mut Ui<'_>,
    snapshot: &ThemeSnapshot,
    id: LabelId,
    active: bool,
    disabled: bool,
) -> Response {
    let fill = color(snapshot.labels[id.raw() as usize]);
    let caption = id.raw().to_string();
    ui.row().disabled(disabled).children(|ui| {
        const SIZE: f32 = 24.0;
        ui.canvas(SIZE, SIZE)
            .rounded(4)
            .aria_role(cpui::accesskit::Role::Button)
            .aria_label(if id == LabelId::NO_LABEL {
                "None (0)".to_owned()
            } else {
                format!("Label {caption}")
            })
            .focusable()
            .paint(move |p| {
                let theme = *p.theme();
                let response = p.response();
                let border = if active {
                    Some((2.0, theme.accent))
                } else if response.hovered() && !disabled {
                    Some((1.0, theme.border_strong))
                } else {
                    None
                };
                let muted = |ink: Color| {
                    if disabled {
                        ink.mix(theme.background, 0.5)
                    } else {
                        ink
                    }
                };
                let (w, h) = (SIZE, SIZE);
                let inset = if let Some((width, ink)) = border {
                    p.rounded(Rect::new(0.0, 0.0, w, h), 4.0, muted(ink));
                    width
                } else {
                    0.0
                };
                let fill = muted(fill);
                p.rounded(
                    Rect::new(inset, inset, w - 2.0 * inset, h - 2.0 * inset),
                    4.0 - inset,
                    fill,
                );
                let font = Font::ui(11.0);
                let width = p.measure(font, &caption);
                p.text(
                    font,
                    ((w - width) / 2.0, (h - 11.0) / 2.0),
                    caption,
                    contrasting_ink(fill),
                );
            })
    })
}

fn luminance(color: Color) -> f32 {
    let linear = |value: f32| {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn contrasting_ink(fill: Color) -> Color {
    let adjusted = luminance(fill) + 0.05;
    if adjusted / 0.05 >= 1.05 / adjusted {
        Color::hex(0x000000)
    } else {
        Color::hex(0xffffff)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_settings::HostSettings;
    use cpui::{App, Context, Key, Offscreen};

    struct Chips {
        settings: HostSettings,
        selected: bool,
        disabled: bool,
        second: Option<Response>,
    }

    impl App for Chips {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let snapshot = self.settings.snapshot();
            ui.row().gap(6).children(|ui| {
                label_chip(ui, snapshot, LabelId::NO_LABEL, self.selected, false);
                self.second = Some(label_chip(ui, snapshot, LabelId::ALL[1], false, false));
                label_chip(ui, snapshot, LabelId::ALL[2], false, self.disabled);
            });
        }
    }

    #[test]
    fn offscreen_selected_hovered_and_disabled_chips_paint_distinct_states() {
        let settings = HostSettings::default();
        let mut ctx = Context::new(settings.cpui_theme());
        let mut target = Offscreen::new_transparent(110.0, 34.0, 1.0).unwrap();
        let mut app = Chips {
            settings,
            selected: false,
            disabled: false,
            second: None,
        };
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        let normal = target.snapshot().pixels.clone();
        app.selected = true;
        app.disabled = true;
        ctx.frame(&mut target, &mut app);
        let states = target.snapshot().pixels.clone();
        let pixel = |pixels: &[u32], x: usize, y: usize| pixels[y * 110 + x];
        assert_ne!(
            pixel(&normal, 12, 1),
            pixel(&states, 12, 1),
            "selection ring"
        );
        assert_eq!(
            pixel(&normal, 12, 4),
            pixel(&states, 12, 4),
            "selection keeps fill"
        );
        assert_ne!(
            pixel(&normal, 72, 4),
            pixel(&states, 72, 4),
            "disabled fill"
        );
        ctx.input.pointer = Some((42.0, 12.0));
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        let hovered = target.snapshot().pixels.clone();
        assert_eq!(
            pixel(&states, 12, 1),
            pixel(&hovered, 12, 1),
            "selection persists"
        );
        assert_ne!(pixel(&states, 42, 0), pixel(&hovered, 42, 0), "hover ring");
        ctx.input.push_key(Key::Tab);
        ctx.frame(&mut target, &mut app);
        ctx.input.push_key(Key::Tab);
        ctx.frame(&mut target, &mut app);
        assert!(app.second.unwrap().focused());
    }

    #[test]
    fn reference_chips_meet_text_contrast_in_enabled_and_disabled_states() {
        let settings = HostSettings::default();
        for rgb in settings.snapshot().labels {
            let fill = color(rgb);
            for background in [
                Color::hex(0xf0f0f0),
                Color::hex(0x1f1f1f),
                Color::hex(0x333333),
            ] {
                for fill in [fill, fill.mix(background, 0.5)] {
                    let bg = luminance(fill);
                    let fg = luminance(contrasting_ink(fill));
                    assert!((bg.max(fg) + 0.05) / (bg.min(fg) + 0.05) >= 4.5);
                }
            }
        }
    }
}
