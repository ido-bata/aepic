//! CPUI panel UI — AE 2026 Properties panel reproduction (#152).
//!
//! The panel reproduces the visible region of the native Properties
//! panel captured in `.tmp/93-ae/main3.png`: the tab strip (panel name
//! plus the panel-menu glyph), three property rows (Align header,
//! Audio row with its speaker glyph and enable control, and the
//! Effects & Presets link), the row separators and the right-edge
//! strip. All geometry is drawn in one canvas at the reference pixel
//! scale so the offscreen capture can be compared 1:1 against the
//! native crop.

use aepic_core::plugin::PluginState;
use aepic_panel::host_settings::HostSettings;
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, Color, FillRule, Font, LineCap, Path, Rect, StrokeStyle, Theme, Ui};

use crate::generated::config::PLUGIN_MATCH_NAME;

/// Reference crop: `main3.png` x1113..1365, y94..198 (253x104 px).
/// The top rows are the shared dock separator above the panel.
const W: f32 = 253.0;
const H: f32 = 104.0;

const BG: u32 = 0x1d1d1d;
const SEP: u32 = 0x050505;
const EDGE: u32 = 0x101010;
const TAB_TEXT: u32 = 0xf2f2f2;
const ROW_TEXT: u32 = 0xd8d8d8;
const ICON: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.55,
};
/// The right-edge strip is a lit vertical band (~rgb 75) that runs the
/// full panel height in the native capture.
const STRIP: u32 = 0x4b4b4b;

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

/// Draws the Audio row's speaker glyph, matching the native AE
/// `S_Audio_Md_N_D` icon (speaker cone plus sound arcs) rendered at the
/// measured ~8x9 px ink silhouette at canvas x10..17, y68..76. The SVG
/// source is 36x36; it is scaled into a local 8x9 box and filled.
fn draw_audio_icon(p: &mut cpui::Painter<'_>) {
    // Map the 36x36 SVG space so its centre lands on the measured ink
    // centre (~canvas 13.5,72) at ~0.24 px/unit.
    let s = 0.24;
    let cx = 13.5;
    let cy = 72.0;
    let map = |vx: f32, vy: f32| (cx + (vx - 18.0) * s, cy + (vy - 18.0) * s);

    // Speaker body (SVG path 1): rear box x0..6.7 y12..24 plus a cone
    // flaring to the right edge x16 spanning y5..31.
    let mut body = Path::new();
    let pts = [
        (0.0, 12.0),
        (0.0, 24.0),
        (6.745, 24.0),
        (16.0, 31.0),
        (16.0, 5.0),
        (6.745, 12.0),
    ];
    for (i, (vx, vy)) in pts.iter().enumerate() {
        let (px, py) = map(*vx, *vy);
        if i == 0 {
            body.move_to(px, py);
        } else {
            body.line_to(px, py);
        }
    }
    body.close();
    p.fill_path(&body, FillRule::NonZero, ICON);

    // Sound arcs (SVG paths 2..4): three thin arcs centred on the speaker
    // mouth (~SVG 17,18) opening to the right, stroked at ~0.8 px.
    let (mx, my) = map(17.0, 18.0);
    let style = StrokeStyle::new(0.8).cap(LineCap::Round);
    for r in [1.6_f32, 2.3, 3.0] {
        let mut arc = Path::new();
        arc.arc((mx, my), r, -1.0, 1.0);
        p.stroke_path(&arc, style, ICON);
    }
}

/// Draws the small panel-menu glyph at the right end of the tab strip.
/// The native glyph is a three-rule menu (S_TabMenu_SM_N): bars at
/// canvas y10..11, y13 and y15..16 spanning x224..230.
fn draw_panel_menu(p: &mut cpui::Painter<'_>) {
    for (y, h) in [(10.0, 2.0), (13.0, 1.0), (15.0, 2.0)] {
        p.rect(Rect::new(224.0, y, 6.0, h), ICON);
    }
}

impl App for Fields {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let response = ui.canvas(W, H).paint(move |p| {
            p.rect(Rect::new(0.0, 0.0, W, H), color(BG));
            // Top shared dock separator (abs y94..97).
            p.rect(Rect::new(0.0, 0.0, W, 1.0), color(0x070707));
            p.rect(Rect::new(0.0, 1.0, W, 2.0), color(0x000000));
            p.rect(Rect::new(0.0, 3.0, W, 1.0), color(0x101010));
            // Tab strip title and panel-menu glyph.
            p.text(Font::ui(10.0), (10.0, 7.0), "プロパティ: 選択なし", color(TAB_TEXT));
            draw_panel_menu(p);
            // Row separators.
            p.rect(Rect::new(0.0, 41.0, W, 1.0), color(0x0a0a0a));
            p.rect(Rect::new(0.0, 42.0, W, 1.0), color(0x1f1f1f));
            p.rect(Rect::new(0.0, 61.0, W, 1.0), color(0x020202));
            p.rect(Rect::new(0.0, 62.0, W, 1.0), color(0x0e0e0e));
            p.rect(Rect::new(0.0, 63.0, W, 1.0), color(0x202020));
            p.rect(Rect::new(0.0, 82.0, W, 1.0), color(0x020202));
            p.rect(Rect::new(0.0, 83.0, W, 1.0), color(0x151515));
            // Bottom edge (abs y196..197).
            p.rect(Rect::new(0.0, 102.0, W, 1.0), color(0x0e0e0e));
            p.rect(Rect::new(0.0, 103.0, W, 1.0), color(0x000000));
            // Content rows.
            p.text(Font::ui(9.5), (9.0, 46.0), "整列", color(ROW_TEXT));
            draw_audio_icon(p);
            p.text(Font::ui(9.5), (30.0, 67.0), "オーディオ", color(ROW_TEXT));
            p.text(Font::ui(9.5), (10.0, 88.0), "エフェクト&プリセット", color(ROW_TEXT));
            // Right-edge strip. In the native capture the lit band does
            // not cover the shared dock separator: it ramps up from the
            // separator and reaches full value around canvas y7.
            p.rect(Rect::new(243.0, 7.0, 6.0, H - 7.0), color(STRIP));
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
        self.last = if (9.0..27.0).contains(&x) {
            "align"
        } else if (10.0..58.0).contains(&x) {
            "audio"
        } else if (10.0..115.0).contains(&x) {
            "effects_presets"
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
