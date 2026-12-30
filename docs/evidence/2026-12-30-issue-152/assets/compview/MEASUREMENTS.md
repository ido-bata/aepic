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

## Preset cards — shared 4-band rounded border

All cards share the same border measured at mid-height, outside → inside:

| offset | color | role |
| --- | --- | --- |
| 0 | `rgb(6,6,6)` | dark outer edge |
| 1 | `rgb(78,80,82)` | mid band |
| 2 | `rgb(140,142,144)` | bright inner line |
| 3 | `rgb(30,32,34)` | inner shadow |
| 4+ | panel bg `rgb(14)` | interior (thumbnail sits on it) |

Corner radius ≈ 5 px (nested rounded-rect fills, radius −1 per inset).

### Left card
- Outer bounds abs x524..621, y274..335 → canvas x9,y4,w98,h62.

### Right lower card (thumbnail preset)
- Outer bounds abs x738..852, y291..335 → canvas x223,y21,w115,h45.

### Right upper preset box
- Outer bounds abs x756..854, y274..294 → canvas x241,y4,w99,h21.
- Sits above the lower card's right portion; shares its right edge.

## Residual (not reproduced)

- **Preset thumbnail illustrations** — each card interior holds a small
  composed graphic (diagonal guide + monitor glyph on the left; a busier
  composition thumbnail on the right). These are content imagery, not UI
  chrome; reproduced as flat panel bg.
- **Fine border anti-aliasing** at corners and 1 px band edges — sub-pixel
  differences remain.

## Comparison metrics (350×75)

- meanDiff 6.81, max 146, px>60: 1237/26250 (top-down BMP decode).
- Residual concentrates in the card interiors (thumbnail illustrations)
  and thin border anti-aliasing — the achievable ceiling for this region
  without reproducing the preset artwork.
