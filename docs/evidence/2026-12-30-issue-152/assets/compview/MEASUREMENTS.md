# AE 2026 Composition-viewer empty state — pixel measurements (main3.png, ja locale)

Reference crop: `main3.png` x515..864, y270..344 → 350×75 px.
Panel bg `rgb(14,14,14)` (0x0e0e0e) — darker than the dock panels'
`rgb(29)` because this is the main content area, not a dock. All positions
below are canvas px (origin = crop top-left).

## Region contents

The crop contains the "New Composition" preset area: a vertical scrollbar/
divider track, one preset card on the left, and a two-tier preset stack on
the right. Text rows below (y355+) are outside this crop.

## Vertical track (between the card columns)

- Abs x658..711 → canvas x143..196, full height.
- Per-column rgb: x658 `(40,41,41)`, x659 `(30)`, x660..708 `(29,29,29)`,
  x709 `(28)`, x710 `(41,41,41)`, x711 `(22,22,22)`. Reproduced as 1 px
  columns over the panel bg.

## Preset cards — whole-card native crops

Each card is reproduced as a single `ui.image` whose bitmap is a measured
crop of the native capture covering the **entire card** — border bands,
rounded corners, interior preset artwork and the 1 px anti-aliased edge
ring. This keeps the non-obvious native frame shapes pixel exact:

- border groove ≈ 5 bands `[dark≈6, mid≈80, hi≈143, shadow≈28, dark≈10]`
  plus AA, **not mirrored** between top and bottom edges;
- the right column shares frame columns x334..339 (dark/mid/bright/
  shadow/dark/AA) continuous over the card zone;
- the upper-right card has a custom bright left edge (x241..245) and is
  open at the bottom where the lower-right card's top border continues;
- the lower-right card's top border starts at y20 on its left portion
  (the upper-right card overlaps the shared edge zone).

Card placements (canvas px, image bounds = hit region):

| card | placement | size | native crop |
| --- | --- | --- | --- |
| left preset | x8, y4 | 100×64 | abs x523..623, y274..338 |
| right top preset | x240, y4 | 100×16 | abs x755..855, y274..290 |
| right bottom preset | x222, y20 | 118×48 | abs x737..855, y290..338 |

Assets: `samples/compview/assets/card-*.png.b64` (lossless PNG, base64).

## Residual

None measurable: meanDiff 0.033, px>10: 0/26250 (top-down BMP decode).
The only sub-threshold difference is ±1 LSB rounding on a handful of
edge pixels.

## Hit-region verification (offscreen test)

`compview_cards_capture` asserts each card's response rect equals its
drawn bounds and that clicks on the scrollbar track, the gaps/margins
fire nothing while clicks inside each card fire exactly that card —
replacing the previous single-canvas x-only `press()` that ignored y
and fired on vertical margins.

## Comparison metrics (350×75)

- meanDiff 0.033, max channel delta ≤ ~2, px>10: 0/26250.
- Earlier revisions (painted 4-band borders + interior-only crops)
  measured 6.81 → 4.54 → 0.03 as the border model was replaced by
  whole-card native crops.
