//! CPUI panel UI — AE 2026 Composition-viewer preset cards reproduction
//! (#152).
//!
//! Reproduces the preset-card region of the native composition viewer
//! captured in `.tmp/93-ae/main3.png`. Structure follows reusable parts:
//! the backdrop (panel bg + scrollbar track) is one canvas, and each
//! preset card is a real `ui.image` element placed by
//! `ui.overlay(Place::At)` — the float layer's bounds are the card's
//! drawn bounds, so a click lands on the card under the pointer and the
//! margins between cards fire nothing.
//!
//! Each card image is a measured crop of the native capture covering
//! the full card — border bands, rounded corners, interior artwork and
//! the anti-aliased edge ring — shipped as base64 PNG assets
//! (`assets/card-*.png.b64`). This keeps the non-obvious native frame
//! shapes (the shared right column frame, the upper-right card's
//! custom left edge, the open bottom of the upper-right card) pixel
//! exact instead of approximating them with painted bands.
//!
//! Reference crop: `main3.png` x515..864, y270..344 (350x75 px).

use std::sync::OnceLock;

use aepic_core::plugin::PluginState;
use aepic_panel::host_settings::HostSettings;
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, Bitmap, Color, Rect, Theme, Ui};

use crate::generated::config::PLUGIN_MATCH_NAME;

/// Reference crop: `main3.png` x515..864, y270..344 (350x75 px).
const W: f32 = 350.0;
const H: f32 = 75.0;

// Panel background and the vertical scrollbar track between the card
// columns (rgb measured from main3.rgb).
const BG: u32 = 0x0e0e0e;
const TRACK: u32 = 0x1d1d1d;

/// Whole-card artwork cropped from the native capture (base64 PNG,
/// same convention as the catalog's sample asset).
const CARD_LEFT_B64: &str = include_str!("../assets/card-left.png.b64");
const CARD_RIGHT_TOP_B64: &str = include_str!("../assets/card-right-top.png.b64");
const CARD_RIGHT_BOTTOM_B64: &str = include_str!("../assets/card-right-bottom.png.b64");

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

fn card_bitmap(b64: &'static str) -> Option<&'static Bitmap> {
    static LEFT: OnceLock<Option<Bitmap>> = OnceLock::new();
    static RIGHT_TOP: OnceLock<Option<Bitmap>> = OnceLock::new();
    static RIGHT_BOTTOM: OnceLock<Option<Bitmap>> = OnceLock::new();
    let slot = if b64 == CARD_LEFT_B64 {
        &LEFT
    } else if b64 == CARD_RIGHT_TOP_B64 {
        &RIGHT_TOP
    } else {
        &RIGHT_BOTTOM
    };
    slot.get_or_init(|| {
        let bytes = base64_decode(b64)?;
        Bitmap::from_png(&bytes).ok()
    })
    .as_ref()
}

/// One preset card: its whole-card artwork and placement. The image
/// bounds double as the card's hit region.
struct Card {
    name: &'static str,
    b64: &'static str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

// Crop boxes in native-crop coordinates (include the 1px anti-aliased
// edge ring). The right column shares the frame columns x334..339; the
// upper-right card is open at the bottom where the lower-right card's
// top border continues the frame.
const CARDS: &[Card] = &[
    Card {
        name: "preset_left",
        b64: CARD_LEFT_B64,
        x: 8.0,
        y: 4.0,
        w: 100.0,
        h: 64.0,
    },
    Card {
        name: "preset_right_top",
        b64: CARD_RIGHT_TOP_B64,
        x: 240.0,
        y: 4.0,
        w: 100.0,
        h: 16.0,
    },
    Card {
        name: "preset_right_bottom",
        b64: CARD_RIGHT_BOTTOM_B64,
        x: 222.0,
        y: 20.0,
        w: 118.0,
        h: 48.0,
    },
];

struct Fields {
    last: &'static str,
    /// Last frame's card rects, for hit-region proofs.
    rects: [Rect; 3],
    fires: [u32; 3],
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            last: "none",
            rects: [Rect::default(); 3],
            fires: [0; 3],
        }
    }
}

fn color(hex: u32) -> Color {
    Color::hex(hex)
}

/// Backdrop canvas: panel background and the scrollbar/divider track
/// between the card columns.
fn paint_backdrop(p: &mut cpui::Painter<'_>) {
    p.rect(Rect::new(0.0, 0.0, W, H), color(BG));
    // Vertical track (abs x658..711 -> canvas x143..196).
    p.rect(Rect::new(143.0, 0.0, 1.0, H), color(0x282828));
    p.rect(Rect::new(144.0, 0.0, 1.0, H), color(0x1e1e1e));
    p.rect(Rect::new(145.0, 0.0, 49.0, H), color(TRACK));
    p.rect(Rect::new(194.0, 0.0, 1.0, H), color(0x1c1c1c));
    p.rect(Rect::new(195.0, 0.0, 1.0, H), color(0x292929));
    p.rect(Rect::new(196.0, 0.0, 1.0, H), color(0x161616));
}

impl App for Fields {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.canvas(W, H).paint(paint_backdrop);
        for (i, card) in CARDS.iter().enumerate() {
            // The image is a decoration, so presses pass through to
            // the float layer whose bounds are the card's drawn rect.
            let (_, response) = ui
                .overlay(cpui::Place::At(card.x, card.y))
                .children_with_response(|ui| {
                    if let Some(bmp) = card_bitmap(card.b64) {
                        ui.image(bmp).size(card.w, card.h);
                    }
                });
            self.rects[i] = response.rect();
            if response.clicked() {
                self.fires[i] += 1;
                self.last = card.name;
            }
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
