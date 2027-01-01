//! CPUI panel UI — AE 2026 Preview panel header reproduction (#152).
//!
//! The panel reproduces the visible region of the native Preview panel
//! captured in `.tmp/93-ae/main3.png`: the tab strip (panel name plus
//! the tab-menu glyph) and the five transport buttons, with the
//! surrounding separators.
//!
//! Structure follows the reusable parts rather than one fixed canvas:
//! chrome (background, separators, tab title) is painted by plain
//! canvases, while each transport control is its own `ui.canvas`
//! element whose bounds are the hit region — a click can only reach
//! the button that was drawn under the pointer, and the heading area
//! above the transport row fires nothing.
//!
//! Reference crop: `main3.png` x1113..1365, y51..97 (253x47 px).
//! The 2 px dock separator at x1111..1112 is frame chrome, not panel.

use aepic_core::plugin::PluginState;
use aepic_panel::host_settings::HostSettings;
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, Color, Font, IconName, Rect, Theme, Ui};

use crate::generated::config::PLUGIN_MATCH_NAME;

/// Reference crop: `main3.png` x1113..1365, y51..97 (253x47 px).
const W: f32 = 253.0;
const H: f32 = 47.0;

const BG: u32 = 0x1d1d1d;
const EDGE: u32 = 0x1f1f1f;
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

/// Vertical bands: header (tab strip + top separators), transport row,
/// bottom separator block.
const HEADER_H: f32 = 22.0; // y0..22
const ROW_H: f32 = 20.0; // y22..42 — transport buttons
const EDGE_H: f32 = 5.0; // y42..47 — bottom separator block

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

/// Each transport button is a 19x20 canvas; centers sit on the native
/// ~19.25 px pitch starting at x41.5 (positions measured from
/// `main3.png`). The glyphs are the distributable `cpui::IconName`
/// set — no traced or captured artwork ships in the sample.
const BUTTON_W: f32 = 19.0;
const BUTTON_H: f32 = ROW_H;
const BUTTON_GAP: f32 = 0.25;
const BUTTONS_X: f32 = 32.0; // first canvas left edge -> center 41.5

/// Side length of each icon's design box inside a button canvas.
const ICON_BOX: f32 = 14.0;

struct Fields {
    playing: bool,
    last: &'static str,
    /// Per-button fire counts, for hit-region proofs.
    fires: [u32; 5],
    /// Last frame's button rects.
    rects: [Rect; 5],
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            playing: false,
            last: "none",
            fires: [0; 5],
            rects: [Rect::default(); 5],
        }
    }
}

fn color(hex: u32) -> Color {
    Color::hex(hex)
}

/// The distributable icon for each transport control. `Play` renders
/// as Pause while `playing` is set (the native swap).
fn transport_icon(kind: Transport, playing: bool) -> IconName {
    match kind {
        Transport::FirstFrame => IconName::SkipBack,
        Transport::PreviousFrame => IconName::Rewind,
        Transport::Play if playing => IconName::Pause,
        Transport::Play => IconName::Play,
        Transport::NextFrame => IconName::FastForward,
        Transport::LastFrame => IconName::SkipForward,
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

/// Header band (y0..22): background, top/bottom separators of the tab
/// strip, panel title and the tab-menu glyph.
fn paint_header(p: &mut cpui::Painter<'_>) {
    p.rect(Rect::new(0.0, 0.0, W, HEADER_H), color(BG));
    for (i, hex) in [0x030303u32, 0x080808, EDGE].iter().enumerate() {
        p.rect(Rect::new(0.0, i as f32, W, 1.0), color(*hex));
    }
    p.text(Font::ui(9.5), (9.0, 5.0), "プレビュー", color(TAB_TEXT));
    draw_tab_menu(p, 66.0);
}

/// Bottom band (y42..47): the separator block under the transport row.
fn paint_bottom(p: &mut cpui::Painter<'_>) {
    p.rect(Rect::new(0.0, 0.0, W, EDGE_H), color(BG));
    for (i, hex) in [0x1e1e1eu32, 0x070707, 0x000000, 0x000000, 0x101010]
        .iter()
        .enumerate()
    {
        p.rect(Rect::new(0.0, i as f32, W, 1.0), color(*hex));
    }
}

impl App for Fields {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let playing = self.playing;
        ui.column().w(W).h(H).bg(color(BG)).children(|ui| {
            ui.canvas(W, HEADER_H).paint(paint_header);
            ui.row()
                .h(ROW_H)
                .pl(BUTTONS_X)
                .gap(BUTTON_GAP)
                .children(|ui| {
                    for (i, kind) in ORDER.iter().enumerate() {
                        let response = ui.canvas(BUTTON_W, BUTTON_H).paint(move |p| {
                            let s = ICON_BOX;
                            let r = Rect::new(
                                (BUTTON_W - s) / 2.0,
                                (BUTTON_H - s) / 2.0,
                                s,
                                s,
                            );
                            p.icon(transport_icon(*kind, playing), r, ICON);
                        });
                        self.rects[i] = response.rect();
                        if response.clicked() {
                            self.fires[i] += 1;
                            self.last = match kind {
                                Transport::Play => {
                                    self.playing = !self.playing;
                                    if self.playing {
                                        "pause"
                                    } else {
                                        "play"
                                    }
                                }
                                kind => kind.name(),
                            };
                        }
                    }
                });
            ui.canvas(W, EDGE_H).paint(paint_bottom);
        });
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
