//! CPUI panel UI — AE 2026 Preview panel header reproduction (#152).
//!
//! The panel reproduces the visible region of the native Preview panel
//! captured in `.tmp/93-ae/main3.png`: the tab strip (panel name plus
//! the tab-menu glyph) and the five transport buttons, with the
//! surrounding separators. All geometry is drawn in one canvas at the
//! reference pixel scale so the offscreen capture can be compared
//! 1:1 against the native crop.

use aepic_core::plugin::PluginState;
use aepic_panel::host_settings::HostSettings;
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, Color, FillRule, Font, Path, Rect, Theme, Ui};

use crate::generated::config::PLUGIN_MATCH_NAME;

/// Reference crop: `main3.png` x1113..1365, y51..97 (253x47 px).
/// The 2 px dock separator at x1111..1112 is frame chrome, not panel.
const W: f32 = 253.0;
const H: f32 = 47.0;

const BG: u32 = 0x1d1d1d;
const EDGE: u32 = 0x1f1f1f;
const SEP_TOP: u32 = 0x030303;
const SEP_BOTTOM: u32 = 0x000000;
const TAB_TEXT: u32 = 0xf2f2f2;
const ICON: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.38,
};

/// The tab-menu glyph renders brighter than the transport icons in the
/// native capture (peak ~140 vs ~116 luminance over the panel bg).
const MENU: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.50,
};

/// Transport button order in the native panel.
const ORDER: [Transport; 5] = [
    Transport::FirstFrame,
    Transport::PreviousFrame,
    Transport::Play,
    Transport::NextFrame,
    Transport::LastFrame,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Transport {
    FirstFrame,
    PreviousFrame,
    Play,
    NextFrame,
    LastFrame,
}

impl Transport {
    fn name(self) -> &'static str {
        match self {
            Transport::FirstFrame => "first_frame",
            Transport::PreviousFrame => "previous_frame",
            Transport::Play => "play",
            Transport::NextFrame => "next_frame",
            Transport::LastFrame => "last_frame",
        }
    }
}

/// Ink-center x of each transport glyph in canvas coordinates, and the
/// y center shared by all five (measured from `main3.png`).
const ICON_CENTERS: [(f32, f32); 5] = [
    (41.5, 32.0),
    (60.0, 32.0),
    (79.5, 32.0),
    (99.5, 32.0),
    (118.5, 32.0),
];

/// Side length of each icon's 36x36 design box in canvas pixels.
const ICON_BOX: f32 = 14.0;

struct Fields {
    playing: bool,
    last: &'static str,
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            playing: false,
            last: "none",
        }
    }
}

fn color(hex: u32) -> Color {
    Color::hex(hex)
}

/// Maps one point of the 36x36 AE icon design space into a `size`x`size`
/// box whose top-left is `(x, y)` in canvas coordinates.
fn icon_point(x: f32, y: f32, bx: f32, by: f32, size: f32) -> (f32, f32) {
    (bx + x / 36.0 * size, by + y / 36.0 * size)
}

fn bar(p: &mut cpui::Painter<'_>, x: f32, y: f32, w: f32, h: f32, bx: f32, by: f32, size: f32) {
    let (x0, y0) = icon_point(x, y, bx, by, size);
    let (x1, y1) = icon_point(x + w, y + h, bx, by, size);
    p.rect(Rect::new(x0, y0, x1 - x0, y1 - y0), ICON);
}

fn tri(p: &mut cpui::Painter<'_>, pts: &[(f32, f32)], bx: f32, by: f32, size: f32) {
    let mut path = Path::new();
    for (i, &(sx, sy)) in pts.iter().enumerate() {
        let (x, y) = icon_point(sx, sy, bx, by, size);
        if i == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.close();
    p.fill_path(&path, FillRule::NonZero, ICON);
}

/// Draws one transport glyph. `kind` selects the AE design; `Play`
/// renders as Pause while `playing` is set (the native swap).
fn draw_transport(p: &mut cpui::Painter<'_>, kind: Transport, playing: bool, cx: f32, cy: f32) {
    let s = ICON_BOX;
    let bx = cx - s / 2.0;
    let by = cy - s / 2.0;
    match kind {
        Transport::FirstFrame => {
            bar(p, 6.0, 8.0, 4.0, 18.0, bx, by, s);
            tri(p, &[(13.0, 17.0), (29.131, 8.064), (29.131, 25.936)], bx, by, s);
        }
        Transport::PreviousFrame => {
            tri(p, &[(19.5, 8.0), (3.0, 17.0), (19.131, 25.936)], bx, by, s);
            bar(p, 24.0, 8.0, 4.0, 18.0, bx, by, s);
        }
        Transport::Play if playing => {
            bar(p, 10.0, 8.0, 5.0, 18.0, bx, by, s);
            bar(p, 21.0, 8.0, 5.0, 18.0, bx, by, s);
        }
        Transport::Play => {
            tri(p, &[(8.5, 8.064), (27.0, 17.0), (11.114, 25.936)], bx, by, s);
        }
        Transport::NextFrame => {
            bar(p, 6.0, 8.0, 4.0, 18.0, bx, by, s);
            tri(p, &[(15.114, 8.064), (31.0, 17.0), (14.5, 25.936)], bx, by, s);
        }
        Transport::LastFrame => {
            tri(p, &[(7.114, 8.064), (23.0, 17.0), (6.869, 25.936)], bx, by, s);
            bar(p, 26.0, 8.0, 4.0, 18.0, bx, by, s);
        }
    }
}

/// The tab-menu glyph (three rules) from `S_TabMenu_SM_N`, drawn at the
/// measured position next to the panel name.
fn draw_tab_menu(p: &mut cpui::Painter<'_>, x: f32) {
    // Three rules matching the native tab-menu glyph: ~6 px wide,
    // bright cores on rows 9/11/14 with faint anti-aliased neighbors.
    for ry in [9.0, 11.0, 14.0] {
        p.rect(Rect::new(x, ry, 6.0, 1.0), MENU);
    }
}

impl App for Fields {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let playing = self.playing;
        let response = ui.canvas(W, H).paint(move |p| {
            p.rect(Rect::new(0.0, 0.0, W, H), color(BG));
            p.rect(Rect::new(0.0, 0.0, W, 2.0), color(SEP_TOP));
            p.rect(Rect::new(0.0, 2.0, W, 1.0), color(EDGE));
            p.rect(Rect::new(0.0, 43.0, W, 4.0), color(SEP_BOTTOM));
            p.text(Font::ui(9.5), (9.0, 5.0), "プレビュー", color(TAB_TEXT));
            draw_tab_menu(p, 66.0);
            for (i, kind) in ORDER.iter().enumerate() {
                let (cx, cy) = ICON_CENTERS[i];
                draw_transport(p, *kind, playing, cx, cy);
            }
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
        // Transport glyph centers are ~19.25 px apart starting at 41.5.
        let index = ((x - 41.5) / 19.25).round() as isize;
        if !(0..5).contains(&index) {
            self.last = "outside";
            return;
        }
        match ORDER[index as usize] {
            Transport::Play => {
                self.playing = !self.playing;
                self.last = if self.playing { "pause" } else { "play" };
            }
            kind => self.last = kind.name(),
        }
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
