//! Shared AE-style panel controls.

use std::fmt::Display;

use aepic_core::LabelId;
use cpui::{Bitmap, Color, Font, IconName, Rect, Response, Style, Ui};

use crate::host_settings::{color, ThemeSnapshot};

pub fn screen_heading(ui: &mut Ui<'_>, title: impl Display) {
    ui.text(title.to_string()).font_medium();
}

pub fn section_heading(ui: &mut Ui<'_>, title: impl Display) {
    ui.text(title.to_string()).text_sm().muted();
}

/// A normal, secondary action with an optional leading icon.
pub fn ghost_button(
    ui: &mut Ui<'_>,
    label: impl Display,
    icon: Option<IconName>,
    disabled: bool,
) -> Response {
    let button = ui.button(label).ghost().disabled(disabled);
    match icon {
        Some(icon) => button.icon(icon).response(),
        None => button.response(),
    }
}

/// Screen navigation. Individual tab responses are returned in item order.
pub fn tabs_underline<T: Copy + PartialEq, const N: usize>(
    ui: &mut Ui<'_>,
    value: &mut T,
    tabs: [(T, &str); N],
) -> [Response; N] {
    let theme = ui.theme();
    let previous = *value;
    ui.row().w_fill().flex_wrap().gap(4).children(|ui| {
        std::array::from_fn(|index| {
            let (tab, title) = tabs[index];
            ui.column().children(|ui| {
                let response = ghost_button(ui, title, None, false);
                let underline = if tab == previous {
                    theme.accent
                } else {
                    theme.border
                };
                ui.row().w_fill().h(2).bg(underline);
                if response.clicked() {
                    *value = tab;
                }
                response
            })
        })
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageFit {
    #[default]
    Contain,
    Stretch,
    Cover,
}

/// A square preview. Contain letterboxes; Cover clips excess pixels.
/// Returns the preview box's response so callers and tests can read its rect.
pub fn image_preview(ui: &mut Ui<'_>, bitmap: &Bitmap, fit: ImageFit, alt: &str) -> Response {
    const SIDE: f32 = 120.0;
    let theme = ui.theme();
    let (width, height) = bitmap.size();
    let (width, height) = (width as f32, height as f32);
    let (width, height) = match fit {
        ImageFit::Stretch => (SIDE, SIDE),
        ImageFit::Contain | ImageFit::Cover => {
            let scale_x = SIDE / width;
            let scale_y = SIDE / height;
            let scale = if fit == ImageFit::Contain {
                scale_x.min(scale_y)
            } else {
                scale_x.max(scale_y)
            };
            (width * scale, height * scale)
        }
    };
    ui.container(
        Style::column()
            .size(SIDE, SIDE)
            .border(1, theme.border)
            .rounded(theme.radius)
            .overflow_hidden(),
    )
    .children_with_response(|ui| {
        // Layout alignment does not center an oversized child in the clip.
        ui.image(bitmap)
            .size(width, height)
            .offset((SIDE - width) / 2.0, (SIDE - height) / 2.0)
            .alt(alt);
    })
    .1
}

/// Compact, single-line row. A selected row remains selected on hover.
/// Returns the row's response so callers and tests can read its rect.
pub fn list_row<'a>(
    ui: &mut Ui<'a>,
    snapshot: &ThemeSnapshot,
    selected: bool,
    contents: impl FnOnce(&mut Ui<'a>),
) -> Response {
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
        .children_with_response(contents)
        .1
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
    use crate::host_settings::{project_theme, HostSettings, ThemeSnapshot};
    use aepic_core::host_settings::HostFont;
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
    fn underline_tabs_switch_page_and_stay_in_bounds_at_panel_widths() {
        #[derive(Default)]
        struct Tabs {
            page: u8,
            rects: [Rect; 2],
        }
        impl App for Tabs {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                self.rects = tabs_underline(ui, &mut self.page, [(0, "Labels"), (1, "Components")])
                    .map(|response| response.rect());
            }
        }

        for width in [230.0, 360.0, 640.0] {
            let mut app = Tabs::default();
            let mut ctx = Context::new(HostSettings::default().cpui_theme());
            let mut target = Offscreen::new_transparent(width, 64.0, 1.0).unwrap();
            for _ in 0..3 {
                ctx.frame(&mut target, &mut app);
            }
            for rect in app.rects {
                assert!(rect.w > 0.0 && rect.h > 0.0 && rect.x + rect.w <= width);
            }
            let rect = app.rects[1];
            ctx.input.pointer = Some((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
            ctx.input.down = true;
            ctx.input.pressed = true;
            ctx.frame(&mut target, &mut app);
            ctx.input.down = false;
            ctx.input.released = true;
            ctx.frame(&mut target, &mut app);
            assert_eq!(app.page, 1, "tab click at {width} pt");
        }
    }

    #[test]
    fn image_fit_letterboxes_stretches_or_crops_without_spilling() {
        struct Preview {
            bitmap: Bitmap,
            fit: ImageFit,
        }

        impl App for Preview {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                image_preview(ui, &self.bitmap, self.fit, "Color bars");
            }
        }

        let row = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let render = |bitmap: &Bitmap, fit| {
            let mut app = Preview {
                bitmap: bitmap.clone(),
                fit,
            };
            let mut ctx = Context::new(HostSettings::default().cpui_theme());
            let mut target = Offscreen::new_transparent(180.0, 140.0, 1.0).unwrap();
            for _ in 0..3 {
                ctx.frame(&mut target, &mut app);
            }
            target.snapshot().pixels.clone()
        };
        let landscape = Bitmap::from_rgba(4, 2, row.repeat(2)).unwrap();
        let contain = render(&landscape, ImageFit::Contain);
        let stretch = render(&landscape, ImageFit::Stretch);
        let cover = render(&landscape, ImageFit::Cover);
        let pixel = |image: &[u32], x, y| image[y * 180usize + x];
        assert_eq!(pixel(&contain, 15, 15) >> 24, 0);
        assert_eq!(pixel(&stretch, 15, 15) >> 24, 255);
        assert_eq!(pixel(&cover, 15, 15) >> 24, 255);
        let red = |p: u32| (p >> 16) & 255;
        let green = |p: u32| (p >> 8) & 255;
        let stretched_edge = pixel(&stretch, 15, 60);
        let cropped_edge = pixel(&cover, 15, 60);
        assert!(red(stretched_edge) > green(stretched_edge));
        assert!(green(cropped_edge) > red(cropped_edge));
        assert_eq!(pixel(&cover, 130, 60) >> 24, 0);

        let portrait = Bitmap::from_rgba(
            2,
            4,
            row.chunks_exact(4)
                .flat_map(|color| color.repeat(2))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let contain = render(&portrait, ImageFit::Contain);
        let cover = render(&portrait, ImageFit::Cover);
        assert_eq!(pixel(&contain, 15, 15) >> 24, 0);
        assert_eq!(pixel(&cover, 15, 15) >> 24, 255);
        let cropped_edge = pixel(&cover, 60, 15);
        assert!(green(cropped_edge) > red(cropped_edge));
        assert_eq!(pixel(&cover, 60, 130) >> 24, 0);
    }

    /// Three label chips at fixed ids, recording each chip's rect.
    struct ChipStrip {
        snapshot: ThemeSnapshot,
        rects: [Rect; 3],
    }

    impl App for ChipStrip {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let snapshot = &self.snapshot;
            let ids = [LabelId::NO_LABEL, LabelId::ALL[1], LabelId::ALL[2]];
            ui.row().gap(6).children(|ui| {
                for (i, id) in ids.iter().enumerate() {
                    let response = label_chip(ui, snapshot, *id, false, false);
                    self.rects[i] = response.rect();
                }
            });
        }
    }

    fn render_chip_strip(snapshot: &ThemeSnapshot) -> (Vec<u32>, [Rect; 3]) {
        let mut app = ChipStrip {
            snapshot: snapshot.clone(),
            rects: [Rect::default(); 3],
        };
        let mut ctx = Context::new(project_theme(snapshot));
        let mut target = Offscreen::new_transparent(110.0, 34.0, 1.0).unwrap();
        for _ in 0..4 {
            ctx.frame(&mut target, &mut app);
        }
        (target.snapshot().pixels.clone(), app.rects)
    }

    /// Pixels inside `rect` of a `width`-stride buffer.
    fn region(pixels: &[u32], width: usize, rect: Rect) -> Vec<u32> {
        let (x0, y0) = (rect.x as usize, rect.y as usize);
        let (w, h) = (rect.w as usize, rect.h as usize);
        (y0..y0 + h)
            .flat_map(|y| (x0..x0 + w).map(move |x| pixels[y * width + x]))
            .collect()
    }

    #[test]
    fn diagnostic_readings_leave_chip_pixels_and_rects_unchanged() {
        let base = HostSettings::default().snapshot().clone();
        let mut next = base.clone();
        next.native.label_samples = Some([Some([9, 9, 9]); 17]);
        next.native.font = Some(HostFont {
            name: vec![0xff],
            number: -3,
            size: i16::MAX,
            style: i16::MIN,
        });
        next.script.reduced_contrast = Some(true);
        next.script.allowed_themes = Some(vec![aepic_core::host_settings::HostThemeName::Light]);
        assert_eq!(project_theme(&next), project_theme(&base));
        let (pixels_a, rects_a) = render_chip_strip(&base);
        let (pixels_b, rects_b) = render_chip_strip(&next);
        assert_eq!(rects_a, rects_b);
        assert_eq!(pixels_a, pixels_b);
    }

    #[test]
    fn label_table_change_recolors_only_the_matching_chip() {
        let base = HostSettings::default().snapshot().clone();
        let mut next = base.clone();
        next.labels[1] = [u16::MAX; 3];
        let (pixels_a, rects_a) = render_chip_strip(&base);
        let (pixels_b, rects_b) = render_chip_strip(&next);
        assert_eq!(rects_a, rects_b, "chip rects are layout, not palette");
        let width = 110usize;
        for i in 0..3 {
            let differs =
                region(&pixels_a, width, rects_a[i]) != region(&pixels_b, width, rects_b[i]);
            assert_eq!(differs, i == 1, "chip {i} pixel diff");
        }
    }

    /// Two selected rows whose rects expose the metric-driven height.
    struct RowPair {
        snapshot: ThemeSnapshot,
        rects: [Rect; 2],
    }

    impl App for RowPair {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let snapshot = &self.snapshot;
            ui.column().children(|ui| {
                for i in 0..2 {
                    let response = list_row(ui, snapshot, true, |ui| {
                        ui.text(format!("row {i}")).text_sm();
                    });
                    self.rects[i] = response.rect();
                }
            });
        }
    }

    #[test]
    fn row_height_metric_relayouts_rows_between_frames() {
        let base = HostSettings::default().snapshot().clone();
        let mut taller = base.clone();
        taller.metrics.row_height = 40;
        for (snapshot, expected) in [(&base, 24.0f32), (&taller, 40.0)] {
            let mut app = RowPair {
                snapshot: snapshot.clone(),
                rects: [Rect::default(); 2],
            };
            let mut ctx = Context::new(project_theme(snapshot));
            let mut target = Offscreen::new_transparent(200.0, 120.0, 1.0).unwrap();
            for _ in 0..4 {
                ctx.frame(&mut target, &mut app);
            }
            let (first, second) = (app.rects[0], app.rects[1]);
            assert_eq!(first.h, expected);
            assert_eq!(second.h, expected);
            assert_eq!(second.y - first.y, expected);
        }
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
