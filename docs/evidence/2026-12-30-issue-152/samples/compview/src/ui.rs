//! CPUI panel UI — preset-card picker inspired by the AE 2026
//! composition viewer capture (#152).
//!
//! The native capture (`.tmp/93-ae/main3.png`, crop x515..864,
//! y270..344) is reference material only: it is not shipped and none
//! of its pixels are embedded. The cards here are aepic's own parts —
//! `ui.card` containers placed by `ui.overlay(Place::At)` over a
//! backdrop canvas, each holding a self-painted thumbnail canvas.
//! Clicking a card selects it (accent border); clicks in the margins
//! between cards fire nothing because each card's response rect is
//! exactly its drawn bounds.
//!
//! Reference crop: `main3.png` x515..864, y270..344 (350x75 px).

use aepic_core::plugin::PluginState;
use aepic_panel::host_settings::HostSettings;
use aepic_sys::AEGP_GlobalRefcon;
use cpui::{App, Color, Rect, Theme, Ui};

use crate::generated::config::PLUGIN_MATCH_NAME;

/// Reference crop: `main3.png` x515..864, y270..344 (350x75 px).
const W: f32 = 350.0;
const H: f32 = 75.0;

// Panel background and the vertical scrollbar track between the card
// columns (rgb measured from main3.rgb).
const BG: u32 = 0x0e0e0e;
const TRACK: u32 = 0x1d1d1d;

/// One preset card: placement and thumbnail variant. The card's own
/// bounds are its hit region.
struct Card {
    name: &'static str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    thumb: usize,
}

// Card placements in crop coordinates (include the 1px anti-aliased
// edge ring of the reference frames).
const CARDS: &[Card] = &[
    Card {
        name: "preset_left",
        x: 8.0,
        y: 4.0,
        w: 100.0,
        h: 64.0,
        thumb: 0,
    },
    Card {
        name: "preset_right_top",
        x: 240.0,
        y: 4.0,
        w: 100.0,
        h: 16.0,
        thumb: 1,
    },
    Card {
        name: "preset_right_bottom",
        x: 222.0,
        y: 20.0,
        w: 118.0,
        h: 48.0,
        thumb: 2,
    },
];

struct Fields {
    last: &'static str,
    /// Index of the selected card, shown by the accent border.
    selected: Option<usize>,
    /// Last frame's card rects, for hit-region proofs.
    rects: [Rect; 3],
    fires: [u32; 3],
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            last: "none",
            selected: None,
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

/// Self-painted preset thumbnails. Three simple, distinct motifs so
/// the cards read as different presets without any image asset.
fn paint_thumb(p: &mut cpui::Painter<'_>, variant: usize) {
    let (w, h) = p.size();
    let t = *p.theme();
    p.rect(Rect::new(0.0, 0.0, w, h), t.surface);
    match variant {
        // Stacked bars, like a layer stack.
        0 => {
            for i in 0..3 {
                let y = 4.0 + i as f32 * 8.0;
                p.rect(Rect::new(5.0, y, w - 10.0, 5.0), t.muted);
                p.rect(Rect::new(5.0, y, (w - 10.0) * (0.9 - i as f32 * 0.25), 5.0), t.accent);
            }
        }
        // Diagonal split.
        1 => {
            p.rect(Rect::new(0.0, 0.0, w, h), t.muted);
            let mut path = cpui::Path::new();
            path.move_to(0.0, h);
            path.line_to(w, 0.0);
            path.line_to(w, h);
            path.close();
            p.fill_path(&path, cpui::FillRule::NonZero, t.accent);
        }
        // 2x2 tile grid.
        _ => {
            let (gw, gh) = ((w - 14.0) / 2.0, (h - 14.0) / 2.0);
            for (ix, iy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let accent = (ix + iy) % 2 == 0;
                let c = if accent { t.accent } else { t.muted };
                p.rounded(
                    Rect::new(
                        5.0 + ix as f32 * (gw + 4.0),
                        5.0 + iy as f32 * (gh + 4.0),
                        gw,
                        gh,
                    ),
                    2.0,
                    c,
                );
            }
        }
    }
}

impl App for Fields {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (border, accent) = {
            let t = ui.theme();
            (t.border, t.accent)
        };
        ui.canvas(W, H).paint(paint_backdrop);
        for (i, card) in CARDS.iter().enumerate() {
            let selected = self.selected == Some(i);
            // The card is the click target. Its thumbnail canvas is a
            // widget of its own, so a press on the artwork resolves to
            // the canvas, not the card — the hit test is the union of
            // both responses, which still equals the drawn card bounds.
            // Clicks in the margins between cards hit neither.
            let ((thumb, card_response), _) = ui
                .overlay(cpui::Place::At(card.x, card.y))
                .children_with_response(|ui| {
                    ui.card()
                        .size(card.w, card.h)
                        .p(3.0)
                        .gap(0.0)
                        .rounded_md()
                        .border(1.0, if selected { accent } else { border })
                        .shadow_sm()
                        .items_center()
                        .justify_center()
                        .children_with_response(|ui| {
                            let (tw, th) = (card.w - 8.0, card.h - 8.0);
                            ui.canvas(tw, th).paint(move |p| paint_thumb(p, card.thumb))
                        })
                });
            self.rects[i] = card_response.rect();
            if card_response.clicked() || thumb.clicked() {
                self.fires[i] += 1;
                self.last = card.name;
                self.selected = if selected { None } else { Some(i) };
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
