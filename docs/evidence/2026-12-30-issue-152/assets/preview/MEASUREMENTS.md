# AE 2026 Preview panel header — pixel measurements (main3.png, ja locale)

Reference crop: `main3.png` x1113..1365, y51..97 → 253×47 px.
The 2 px dock separator at x1111..1112 (rgb 0/7) is frame chrome, excluded.
Panel bg `#1d1d1d` (rgb 29). All positions below are canvas px (origin = crop top-left).

## Separators / edges
- Top: y0 rgb(2), y1 rgb(7), y2 rgb(31) — 3 px border above tab row
- Bottom: y43 rgb(7), y44-45 rgb(0), y46 rgb(16) — 4 px border below
- Left/right: panel bg to edge; right edge is window edge (no border)

## Tab label "プレビュー" + tab-menu glyph
- Text ink: x10–46, y6–14 (62×9 px incl. faint rows); drawn at (9,5), Font::ui(9.5)
- Tab-menu glyph: three rules, ink x66–71, bright cores y9/y11/y14, faint halos y8/y12–13
  (native `S_TabMenu_SM_N` proportions; rendered brighter than transport icons)

## Transport row (order: First / Prev / Play / Next / Last)
- Ink-centers x: 41.5, 60.0, 79.5, 99.5, 118.5 (pitch ≈19.25 px), y center 32.0
- Ink extent per glyph ≈ x±5, y28–34 (7 px tall)
- Play (3rd) swaps to Pause (two vertical bars) while playing
- Icon alpha ≈0.38 over bg (peak lum ~115); tab-menu alpha ≈0.50 (peak ~140)

## Comparison metrics (253×47)

- meanDiff 2.45, px>60: 165/11891 — residual is almost entirely the text
  glyphs: CPUI 0.1.4 offscreen uses the platform font; the AE font is
  recorded but not applied (documented limitation). Geometry/spacing/colors
  are matched.
- An earlier revision of this record reported meanDiff 9.57 because the
  offscreen BMP was decoded bottom-up; the corrected top-down decode gives
  2.45 (component-based rewrite, per-button canvases).
