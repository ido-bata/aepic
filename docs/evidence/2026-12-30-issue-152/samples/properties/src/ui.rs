//! CPUI panel UI — AE 2026 Properties panel reproduction (#152).
//!
//! The panel reproduces the visible region of the native Properties
//! panel captured in `.tmp/93-ae/main3.png`: the tab strip (panel name
//! plus the panel-menu glyph), three property rows (Align header,
//! Audio row with its speaker glyph, and the Effects & Presets link),
//! the row separators and the right-edge strip.
//!
//! Structure follows the reusable parts rather than one fixed canvas:
//! decorative chrome (background, separators, strip, tab title) is
//! painted by plain canvases, while each property row is a real
//! `ui.row()` container whose response rect *is* the hit region —
//! clicks can only land on the row band that was drawn. Row icons are
//! the native glyphs bundled as PNG assets and shown through
//! `ui.image`, the same image path the Components catalog uses.
//!
//! Reference crop: `main3.png` x1113..1365, y94..198 (253x104 px).

use std::sync::OnceLock;

use aepic_core::plugin::PluginState;
use aepic_panel::host_settings::HostSettings;
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, Bitmap, Color, Font, Rect, Response, Theme, Ui};

use crate::generated::config::PLUGIN_MATCH_NAME;

/// Reference crop: `main3.png` x1113..1365, y94..198 (253x104 px).
/// The top rows are the shared dock separator above the panel.
const W: f32 = 253.0;
const H: f32 = 104.0;

const BG: u32 = 0x1d1d1d;
const TAB_TEXT: u32 = 0xf2f2f2;
const ROW_TEXT: u32 = 0xd8d8d8;
const ICON: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.55,
};

/// Vertical layout, in canvas px. The crop is a window into a taller
/// panel: three row bands sit between four separator blocks.
const HEADER_H: f32 = 43.0; // y0..43 — dock sep, tab strip, sep block 1
const ROW_H: f32 = 17.0; // align + audio rows (y43..60, y64..81)
const SEP_H: f32 = 4.0; // separator blocks (y60..64, y81..85)
const FX_H: f32 = 16.0; // effects row (y85..101)
const EDGE_H: f32 = 3.0; // bottom edge (y101..104)
/// Rows stop before the right-edge strip; the strip is host chrome.
const ROW_W: f32 = 240.0;

/// Bundled native glyphs (PNG inside base64 text, same convention as
/// `assets/sample.png.b64` in the Components catalog).
const AUDIO_ICON_B64: &str = include_str!("../assets/audio-icon.png.b64");
const FX_ICON_B64: &str = include_str!("../assets/fx-icon.png.b64");

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut nbits = 0u32;
    for &b in text.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        acc = (acc << 6) | val(b)?;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
    }
    Some(out)
}

fn icon_bitmap(b64: &'static str) -> Option<&'static Bitmap> {
    static AUDIO: OnceLock<Option<Bitmap>> = OnceLock::new();
    static FX: OnceLock<Option<Bitmap>> = OnceLock::new();
    let slot = if b64 == AUDIO_ICON_B64 {
        &AUDIO
    } else {
        &FX
    };
    slot.get_or_init(|| {
        let bytes = base64_decode(b64)?;
        Bitmap::from_png(&bytes).ok()
    })
    .as_ref()
}

struct Fields {
    last: &'static str,
    /// Per-row fire counts: proves an intended row fires exactly once
    /// and that margin/separator/strip clicks fire zero times.
    fires: [u32; 3],
    /// Last frame's row rects, for tests that assert hit region ==
    /// drawn region.
    rects: [Rect; 3],
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            last: "none",
            fires: [0; 3],
            rects: [Rect::default(); 3],
        }
    }
}

fn color(hex: u32) -> Color {
    Color::hex(hex)
}

/// The small panel-menu glyph at the right end of the tab strip.
/// The native glyph is a three-rule menu (S_TabMenu_SM_N): bars at
/// canvas y10..11, y13 and y15..16 spanning x224..230.
fn draw_panel_menu(p: &mut cpui::Painter<'_>) {
    for (y, h) in [(10.0, 2.0), (13.0, 1.0), (15.0, 2.0)] {
        p.rect(Rect::new(224.0, y, 6.0, h), ICON);
    }
}

/// Header band (y0..43): shared dock separator, tab title, panel-menu
/// glyph and the first row-separator block (y40..42).
fn paint_header(p: &mut cpui::Painter<'_>) {
    p.rect(Rect::new(0.0, 0.0, W, HEADER_H), color(BG));
    // Top shared dock separator (abs y94..97).
    p.rect(Rect::new(0.0, 0.0, W, 1.0), color(0x070707));
    p.rect(Rect::new(0.0, 1.0, W, 2.0), color(0x000000));
    p.rect(Rect::new(0.0, 3.0, W, 1.0), color(0x101010));
    p.text(
        Font::ui(10.0),
        (10.0, 7.0),
        "プロパティ: 選択なし",
        color(TAB_TEXT),
    );
    draw_panel_menu(p);
    // Separator block 1 (canvas y40..42).
    p.rect(Rect::new(0.0, 40.0, 239.0, 1.0), color(0x1a1a1a));
    p.rect(Rect::new(0.0, 41.0, 239.0, 1.0), color(0x080808));
    p.rect(Rect::new(0.0, 42.0, 239.0, 1.0), color(0x1e1e1e));
}

/// A separator block canvas. `rows` are the measured per-row colors,
/// top to bottom; lines stop at x239 where the right-edge strip
/// begins (the native lines do not run under the strip).
fn paint_separator(p: &mut cpui::Painter<'_>, rows: &[u32]) {
    p.rect(Rect::new(0.0, 0.0, W, SEP_H), color(BG));
    for (i, hex) in rows.iter().enumerate() {
        p.rect(Rect::new(0.0, i as f32, 239.0, 1.0), color(*hex));
    }
}

/// Bottom edge band (y101..104): the last separator block plus the
/// panel's bottom border rows.
fn paint_bottom(p: &mut cpui::Painter<'_>) {
    p.rect(Rect::new(0.0, 0.0, W, EDGE_H), color(BG));
    p.rect(Rect::new(0.0, 0.0, 239.0, 1.0), color(0x1f1f1f));
    p.rect(Rect::new(0.0, 1.0, 239.0, 1.0), color(0x0e0e0e));
    p.rect(Rect::new(0.0, 2.0, 239.0, 1.0), color(0x000000));
}

/// Right-edge strip. A lit vertical band with soft edges that ramps up
/// through the top separator rows and reaches full value around y7; it
/// is decoration, not a hit target. Painted in strip-local coordinates
/// (the canvas is 13 px wide, positioned at canvas x240).
fn paint_strip(p: &mut cpui::Painter<'_>) {
    // Column profile measured from the native crop, canvas x240..252.
    const COLS: [(f32, f32, u32); 13] = [
        (0.0, 1.0, 0x1e1e1e),
        (1.0, 1.0, 0x1a1a1a),
        (2.0, 1.0, 0x2e2e2e),
        (3.0, 1.0, 0x4f4f4f),
        (4.0, 1.0, 0x4b4b4b),
        (5.0, 1.0, 0x4b4b4b),
        (6.0, 1.0, 0x4b4b4b),
        (7.0, 1.0, 0x4c4c4c),
        (8.0, 1.0, 0x484848),
        (9.0, 1.0, 0x202020),
        (10.0, 1.0, 0x1c1c1c),
        (11.0, 1.0, 0x1e1e1e),
        (12.0, 1.0, 0x070707),
    ];
    // Top ramp (native y0..6 rises from the dock separator to the
    // full band value at y7).
    for (y, hex) in [
        (0.0, 0x070707u32),
        (1.0, 0x000000),
        (2.0, 0x000000),
        (3.0, 0x101010),
        (4.0, 0x202020),
        (5.0, 0x191919),
        (6.0, 0x2e2e2e),
    ] {
        p.rect(Rect::new(0.0, y, 13.0, 1.0), color(hex));
    }
    for (x, w, hex) in COLS {
        p.rect(Rect::new(x, 7.0, w, H - 7.0), color(hex));
    }
}

/// One property row: a real container whose bounds are the hit
/// region. `index` selects the fire counter; `icon` is an optional
/// bundled glyph shown before the label.
fn property_row(
    ui: &mut Ui<'_>,
    fields: &mut Fields,
    index: usize,
    name: &'static str,
    icon: Option<&Bitmap>,
    label: &str,
    height: f32,
) -> Response {
    let ((), response) = ui
        .row()
        .w(ROW_W)
        .h(height)
        .pl(9.0)
        .gap(0.0)
        .items_center()
        .children_with_response(|ui| {
            if let Some(bmp) = icon {
                let (w, h) = bmp.size();
                ui.image(bmp).size(w as f32, h as f32);
            }
            ui.text(label).text_size(9.5).text_color(color(ROW_TEXT));
        });
    fields.rects[index] = response.rect();
    if response.clicked() {
        fields.fires[index] += 1;
        fields.last = name;
    }
    response
}

impl App for Fields {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let audio = icon_bitmap(AUDIO_ICON_B64);
        let fx = icon_bitmap(FX_ICON_B64);
        // Root row: the content column (240 px) plus the right-edge
        // strip canvas (13 px). The strip is a normal flow sibling, so
        // it spans the row bands without an overlay and stays clear of
        // every hit region.
        ui.row().w(W).h(H).bg(color(BG)).children(|ui| {
            ui.column().w(ROW_W).h(H).children(|ui| {
                ui.canvas(ROW_W, HEADER_H).paint(paint_header);
                property_row(ui, self, 0, "align", None, "整列", ROW_H);
                ui.canvas(ROW_W, SEP_H).paint(|p| {
                    paint_separator(p, &[0x1b1b1b, 0x000000, 0x0d0d0d, 0x1f1f1f])
                });
                property_row(ui, self, 1, "audio", audio, "オーディオ", ROW_H);
                ui.canvas(ROW_W, SEP_H).paint(|p| {
                    paint_separator(p, &[0x151515, 0x000000, 0x141414, 0x1f1f1f])
                });
                property_row(
                    ui,
                    self,
                    2,
                    "effects_presets",
                    fx,
                    "エフェクト&プリセット",
                    FX_H,
                );
                ui.canvas(ROW_W, EDGE_H).paint(paint_bottom);
            });
            // The strip canvas has no click handler: clicks there fire
            // nothing.
            ui.canvas(13.0, H).paint(paint_strip);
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
