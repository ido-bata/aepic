//! CPUI panel UI — AE 2026 Composition-viewer empty-state preset cards
//! reproduction (#152).
//!
//! Reproduces the two preset/thumbnail cards shown in the empty
//! composition viewer captured in `.tmp/93-ae/main3.png`: each card is a
//! dark inset rectangle with a two-tone border (dim outer edge, bright
//! inner line). Internal preset illustrations are approximated; they are
//! the documented residual. All geometry is drawn in one canvas at the
//! reference pixel scale so the offscreen capture can be compared 1:1
//! against the native crop.

use aepic_core::plugin::PluginState;
use aepic_panel::host_settings::HostSettings;
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, Color, FillRule, Path, Rect, Theme, Ui};

use crate::generated::config::PLUGIN_MATCH_NAME;

/// Reference crop: `main3.png` x515..864, y270..344 (350x75 px).
const W: f32 = 350.0;
const H: f32 = 75.0;

// Panel background and the vertical scrollbar track that sits between the
// two preset cards in the native capture (rgb measured from main3.rgb).
const BG: u32 = 0x0e0e0e;
const TRACK: u32 = 0x1d1d1d;

// Preset-card border bands, outside -> inside (measured at mid-height).
const EDGE_DARK: u32 = 0x060606;
const EDGE_MID: u32 = 0x4e5052;
const EDGE_HI: u32 = 0x8c8e90;
const EDGE_SHADOW: u32 = 0x1e2022;

struct Fields {
    last: &'static str,
}

impl Default for Fields {
    fn default() -> Self {
        Self { last: "none" }
    }
}

fn color(hex: u32) -> Color {
    Color::hex(hex)
}

/// Rounded-rectangle path, clockwise from the top edge.
fn rr(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let r = r.max(0.0).min(w.min(h) / 2.0);
    let mut p = Path::new();
    if r <= 0.0 {
        p.move_to(x, y)
            .line_to(x + w, y)
            .line_to(x + w, y + h)
            .line_to(x, y + h)
            .close();
        return p;
    }
    let pi = std::f32::consts::PI;
    p.move_to(x + r, y)
        .line_to(x + w - r, y)
        .arc((x + w - r, y + r), r, -pi / 2.0, 0.0)
        .line_to(x + w, y + h - r)
        .arc((x + w - r, y + h - r), r, 0.0, pi / 2.0)
        .line_to(x + r, y + h)
        .arc((x + r, y + h - r), r, pi / 2.0, pi)
        .line_to(x, y + r)
        .arc((x + r, y + r), r, pi, 3.0 * pi / 2.0)
        .close();
    p
}

fn fill(p: &mut cpui::Painter<'_>, x: f32, y: f32, w: f32, h: f32, r: f32, c: u32) {
    let path = rr(x, y, w, h, r);
    p.fill_path(&path, FillRule::NonZero, color(c));
}

/// One preset card: a four-band rounded border (dark / mid / bright /
/// shadow) around the panel background. The preset thumbnail illustration
/// is the documented residual and is left as the flat panel background.
/// `x,y,w,h` are canvas px for the card's outer bounds.
fn draw_card(p: &mut cpui::Painter<'_>, x: f32, y: f32, w: f32, h: f32) {
    const R: f32 = 5.0;
    fill(p, x, y, w, h, R, EDGE_DARK);
    fill(p, x + 1.0, y + 1.0, w - 2.0, h - 2.0, R - 1.0, EDGE_MID);
    fill(p, x + 2.0, y + 2.0, w - 4.0, h - 4.0, R - 2.0, EDGE_HI);
    fill(p, x + 3.0, y + 3.0, w - 6.0, h - 6.0, R - 3.0, EDGE_SHADOW);
    fill(p, x + 4.0, y + 4.0, w - 8.0, h - 8.0, R - 4.0, BG);
}

/// Vertical scrollbar/divider track between the cards (abs x658..711).
fn draw_track(p: &mut cpui::Painter<'_>) {
    // canvas x = abs - 515, so abs658..711 -> canvas143..196.
    p.rect(Rect::new(143.0, 0.0, 1.0, H), color(0x282828)); // abs658
    p.rect(Rect::new(144.0, 0.0, 1.0, H), color(0x1e1e1e)); // abs659
    p.rect(Rect::new(145.0, 0.0, 49.0, H), color(TRACK)); // abs660..708
    p.rect(Rect::new(194.0, 0.0, 1.0, H), color(0x1c1c1c)); // abs709
    p.rect(Rect::new(195.0, 0.0, 1.0, H), color(0x292929)); // abs710
    p.rect(Rect::new(196.0, 0.0, 1.0, H), color(0x161616)); // abs711
}

impl App for Fields {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let response = ui.canvas(W, H).paint(move |p| {
            p.rect(Rect::new(0.0, 0.0, W, H), color(BG));
            draw_track(p);
            // Left preset card: native abs x524..621, y274..335.
            draw_card(p, 9.0, 4.0, 98.0, 62.0);
            // Right preset card (main, with thumbnail): native abs x738..852,
            // y291..335.
            draw_card(p, 223.0, 21.0, 115.0, 45.0);
            // Right upper preset box: native abs x756..854, y274..294.
            draw_card(p, 241.0, 4.0, 99.0, 21.0);
        });
        if response.clicked() {
            if let Some((x, _y)) = ui.pointer() {
                self.press(x);
            }
        }
    }
}

impl Fields {
    fn press(&mut self, x: f32) {
        self.last = if (9.0..107.0).contains(&x) {
            "preset_left"
        } else if (224.0..338.0).contains(&x) {
            "preset_right"
        } else {
            "outside"
        };
    }
}

pub struct PanelApp {
    refcon: AEGP_GlobalRefcon,
    host_settings: HostSettings,
    fields: Fields,
}

impl PanelApp {
    pub fn new(refcon: AEGP_GlobalRefcon) -> Self {
        let mut host_settings = HostSettings::with_label_samples();
        // SAFETY: The create-panel hook provides the live main-thread refcon.
        let state = unsafe { PluginState::from_global_refcon(refcon) };
        host_settings.resolve(state.ae());
        Self {
            refcon,
            host_settings,
            fields: Fields::default(),
        }
    }

    pub(crate) fn initial_theme(&self) -> Theme {
        self.host_settings.cpui_theme()
    }

    pub(crate) fn prepare_theme(&mut self) -> Theme {
        // SAFETY: The macro checks plugin lifetime before invoking this callback.
        let state = unsafe { PluginState::from_global_refcon(self.refcon) };
        self.host_settings.refresh(state.ae(), PLUGIN_MATCH_NAME);
        self.initial_theme()
    }
}

impl App for PanelApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.fields.ui(ui);
    }
}

#[cfg(test)]
#[path = "offscreen.rs"]
mod offscreen;
