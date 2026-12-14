//! Components catalog — a working gallery of the CPUI widgets this
//! project can use, plus layout and image-asset examples.
//!
//! This module is sample code, not framework: deleting `catalog` (and
//! its `mod catalog;` line in `lib.rs`) leaves the label tool and the
//! aepic integration routes untouched. Everything here uses only the
//! public `cpui` API surface — check `ui.*` methods and `cpui::Style`
//! before reaching for custom painting.

use std::sync::OnceLock;

use cpui::{Bitmap, Ui};

/// Demo widget state for the catalog. Every field maps to one control;
/// keep it small — real apps keep state in their own model types.
#[derive(Default)]
pub struct CatalogState {
    pub checked: bool,
    pub toggle_on: bool,
    pub switch_on: bool,
    /// Radio selection: 0 = Draft, 1 = Review.
    pub radio: u8,
    /// Select index into [`SELECT_OPTIONS`].
    pub select: usize,
    pub text: String,
    /// Number-input value (1..=99).
    pub count: f64,
    /// Slider value (0..=100).
    pub level: f64,
    /// Inner-tabs selection (0 = Overview, 1 = Details).
    pub tab: usize,
    /// Click counter for the demo button.
    pub clicks: u32,
    /// Image fit mode: 0 = contain, 1 = stretch, 2 = cover.
    pub fit: usize,
    /// Widget rects for the e2e boundary (feature `e2e` only).
    #[cfg(feature = "e2e")]
    pub rects: Vec<(String, cpui::Rect)>,
}

const SELECT_OPTIONS: [(usize, &str); 3] = [
    (0, "Compact"),
    (1, "Comfortable"),
    (2, "Spacious"),
];

const FIT_OPTIONS: [(usize, &str); 3] = [
    (0, "Contain"),
    (1, "Stretch"),
    (2, "Cover"),
];

const TAB_OPTIONS: [(usize, &str); 2] = [(0, "Overview"), (1, "Details")];

/// The bundled sample image — compiled into the binary, so it works in
/// the installed `.plugin` bundle with no filesystem or network access.
const SAMPLE_PNG: &[u8] = include_bytes!("../assets/sample.png");

/// Decoded once per process; `None` only if the bundled PNG is corrupt
/// (it is embedded at compile time, so this cannot go missing at run
/// time the way a loose file could).
fn sample_bitmap() -> Option<&'static Bitmap> {
    static BMP: OnceLock<Option<Bitmap>> = OnceLock::new();
    BMP.get_or_init(|| Bitmap::from_png(SAMPLE_PNG).ok()).as_ref()
}

/// Renders the whole catalog inside a scroll area that fills whatever
/// space the panel gives it.
pub fn render(ui: &mut Ui<'_>, s: &mut CatalogState) {
    #[cfg(feature = "e2e")]
    s.rects.clear();
    ui.scroll()
        .w_fill()
        .h_fill()
        .gap(14)
        .children(|ui| {
            // Widgets before media: the interactive demos stay near the
            // top so they are reachable without scrolling (and so the
            // e2e click targets are never clipped below the fold).
            layout_section(ui);
            widgets_section(ui, s);
            media_section(ui, s);
        });
}

/// Section heading + muted explainer, the catalog's only "component"
/// convention — copy this pattern for app screens.
fn section(ui: &mut Ui<'_>, title: &str, note: &str) {
    ui.heading(title);
    ui.text(note).text_sm().muted();
}

/// Grid/row/column/spacing examples. `ui.grid(px)` auto-fits as many
/// columns as the width allows, so the same code handles narrow and
/// wide panels; `col_span` lets one cell take extra columns.
fn layout_section(ui: &mut Ui<'_>) {
    section(
        ui,
        "Layout",
        "ui.grid(min_px) auto-fits columns; ui.row/column compose; \
         gap/padding/scroll handle the rest.",
    );
    ui.grid(96.0).gap(8).children(|ui| {
        for i in 1..=6 {
            let card = if i == 1 {
                // `col_span` is a container method: set it before
                // `children`, which consumes the container.
                ui.card().col_span(2)
            } else {
                ui.card()
            };
            card.gap(2).children(|ui| {
                ui.text(format!("Cell {i}")).text_sm();
                ui.text("auto-fit").text_sm().muted();
            });
        }
    });
    ui.row().gap(8).children(|ui| {
        ui.button("Row item");
        ui.button("Another").primary();
        ui.text("spacing via gap()").text_sm().muted();
    });
}

/// Bundled-image examples: contain preserves aspect inside a fixed
/// box, stretch ignores it, cover fills the box and crops the overflow.
fn media_section(ui: &mut Ui<'_>, s: &mut CatalogState) {
    section(
        ui,
        "Media",
        "assets/sample.png is include_bytes!-ed into the binary — no \
         CWD, checkout path, or URL involved. Swap the file or the \
         include! path to change the artwork.",
    );
    ui.row().gap(8).items_center().children(|ui| {
        ui.select(&mut s.fit, &FIT_OPTIONS).w(120);
        ui.text("fit mode").text_sm().muted();
    });

    let Some(bmp) = sample_bitmap() else {
        ui.text("sample.png failed to decode").text_sm().muted();
        return;
    };
    let (bw, bh) = bmp.size();
    // 120x120 demo window; cover/contain math stays in logical pixels.
    const BOX: f32 = 120.0;
    let scale_contain = (BOX / bw as f32).min(BOX / bh as f32);
    let scale_cover = (BOX / bw as f32).max(BOX / bh as f32);
    let t = ui.theme();
    let frame = cpui::Style::column()
        .size(BOX, BOX)
        .items_center()
        .justify_center()
        .border(1.0, t.border)
        .rounded(6.0)
        .overflow_hidden();
    match s.fit {
        1 => {
            // Stretch: the bitmap is scaled to the whole box, aspect
            // ratio is NOT preserved.
            ui.container(frame).children(|ui| {
                ui.image(bmp).size(BOX, BOX).alt("sample stretched");
            });
            ui.text("stretch — aspect ignored").text_sm().muted();
        }
        2 => {
            // Cover: scale until the box is filled, then let
            // overflow_hidden crop the centered overflow.
            ui.container(frame).children(|ui| {
                ui.image(bmp)
                    .size(bw as f32 * scale_cover, bh as f32 * scale_cover)
                    .alt("sample cover-cropped");
            });
            ui.text("cover — fills box, crops overflow").text_sm().muted();
        }
        _ => {
            ui.container(frame).children(|ui| {
                ui.image(bmp)
                    .size(bw as f32 * scale_contain, bh as f32 * scale_contain)
                    .alt("sample contained");
            });
            ui.text("contain — aspect preserved, letterboxed").text_sm().muted();
        }
    }
    ui.text(format!("intrinsic {bw}x{bh}px — decoded once via OnceLock"))
        .text_sm()
        .muted();
}

/// Interactive widget samples grouped by category, with representative
/// states (default / toggled / disabled). Every control is live — the
/// catalog is a working demo, not a static mock.
fn widgets_section(ui: &mut Ui<'_>, s: &mut CatalogState) {
    section(
        ui,
        "Widgets",
        "Buttons, toggles, inputs, selection and data widgets from the \
         pinned cpui version. Disabled and empty states are shown \
         alongside the live ones.",
    );

    ui.heading("Buttons").text_sm();
    ui.row().gap(8).flex_wrap().children(|ui| {
        ui.button("Default");
        ui.button("Primary").primary();
        let resp = ui.button(format!("Clicked {} times", s.clicks)).response();
        #[cfg(feature = "e2e")]
        s.rects.push(("catalog_button".into(), resp.rect()));
        if resp.clicked() {
            s.clicks += 1;
        }
        ui.button("Disabled").disabled(true);
    });

    ui.heading("Selection").text_sm();
    ui.column().gap(6).children(|ui| {
        let resp = ui.checkbox(&mut s.checked, "Checkbox demo").response();
        #[cfg(feature = "e2e")]
        s.rects.push(("catalog_checkbox".into(), resp.rect()));
        ui.toggle(&mut s.toggle_on, "Toggle demo");
        ui.switch(&mut s.switch_on, "Switch demo");
        ui.row().gap(12).children(|ui| {
            ui.radio(&mut s.radio, 0u8, "Draft");
            ui.radio(&mut s.radio, 1u8, "Review");
        });
        ui.row().gap(8).items_center().children(|ui| {
            ui.select(&mut s.select, &SELECT_OPTIONS).w(140);
            ui.text("select").text_sm().muted();
        });
    });

    ui.heading("Input").text_sm();
    ui.column().gap(6).children(|ui| {
        let resp = ui
            .text_input(&mut s.text)
            .placeholder("Text input")
            .response();
        #[cfg(feature = "e2e")]
        s.rects.push(("catalog_text".into(), resp.rect()));
        ui.row().gap(8).items_center().children(|ui| {
            ui.number_input(&mut s.count, 1.0..=99.0);
            ui.text("1–99").text_sm().muted();
        });
        ui.row().gap(8).items_center().children(|ui| {
            ui.slider(&mut s.level, 0.0..=100.0).w(160);
            ui.text(format!("{:.0}", s.level)).text_sm().muted();
        });
    });

    ui.heading("Navigation & data").text_sm();
    ui.column().gap(6).children(|ui| {
        ui.tabs(&mut s.tab, &TAB_OPTIONS);
        match s.tab {
            1 => ui.text("Details tab content.").text_sm(),
            _ => ui.text("Overview tab content.").text_sm(),
        };
        ui.list(3).row_height(24).h(72).show(|ui, row| {
            ui.text(format!("List row {}", row + 1)).text_sm();
        });
        let columns = [
            cpui::TableColumn::new("Name"),
            cpui::TableColumn::new("Status").w(80),
        ];
        ui.table(&columns, 3).show(|row, i| {
            let names = ["alpha", "beta", "gamma"];
            row.text(names[i]);
            row.text(if i == 1 { "error" } else { "ok" }).muted();
        });
    });

    ui.heading("States").text_sm();
    ui.column().gap(6).disabled(true).children(|ui| {
        let mut off = false;
        ui.checkbox(&mut off, "Disabled checkbox");
        ui.button("Disabled button").primary();
        ui.text("A disabled container dims everything inside it.")
            .text_sm()
            .muted();
    });
    ui.text("Empty state example:").text_sm().muted();
    ui.card().children(|ui| {
        ui.text("No items yet").muted();
        ui.text("Add one to see it here.").text_sm().muted();
    });
}
