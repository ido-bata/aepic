# AE 2026 Properties panel — pixel measurements (main3.png, ja locale)

Reference crop: `main3.png` x1113..1365, y94..198 → 253×104 px.
Panel bg `#1d1d1d` (rgb 29). All positions below are canvas px
(origin = crop top-left). The top 4 rows are the shared dock
separator above the panel.

## Edges / separators
- Top (shared dock edge): y0 rgb(7), y1-2 rgb(0), y3 rgb(16) — 4 px
- Row separators: y41-42 (rgb 10/31), y61-63 (rgb 2/14/32),
  y82-83 (rgb 2/21), bottom y102-103 (rgb 14/0)
- Right-edge strip: x243-248, rgb(75) lit band, full height

## Tab strip
- Title "プロパティ: 選択なし": ink x11-98, y8-16 (peak lum ~214)
- Panel-menu glyph (`S_TabMenu_SM_N`, three rules): ink x224-230,
  bright cores y10-11 / y13 / y15-16

## Content rows (20 px pitch, label column at x9-10)
- Row 1 "整列": text ink x10-27, y48-55
- Row 2 "オーディオ": audio icon (`S_Audio_Md_N_D`, speaker + arcs)
  ink x10-17, y68-76; label text follows (~x29+)
- Row 3 "エフェクト&プリセット": link text ink x10-112, y89-97
  (renders brighter/bolder than the plain rows, peak lum ~204)

## Right-edge strip
- Lit band x243-248 (~rgb 75). It does NOT cover the shared dock
  separator: native reaches full value ~y7 after a short ramp, so the
  reproduction draws it from y7 (was y0; fixing this moved meanDiff
  4.93 -> 4.84).

## Comparison metrics (253×104)
- meanDiff 4.51, px>30: 1666/26312（IconName グリフへ置換後）
- (Top-down BMP decode; an earlier bottom-up decode reported 4.84 — the
  panel is vertically near-uniform so the flip barely moved the score.)
- Residual is text glyphs plus the row icons: CPUI 0.1.4 offscreen uses
  the platform font; the AE font is recorded but not applied
  (documented limitation). Row text widths therefore differ a few px
  (row2 label runs wider, row3 link runs narrower) while baselines and
  x-anchors match. Separators, strip and tab glyph geometry/colors are
  matched. Row icons are distributable `cpui::IconName` glyphs placed
  with `ui.icon` — the native speaker/`S_Audio_Md_N_D` trace is not
  shipped (audit requirement). The remaining diff rows (y8-16 title,
  y47-55 row1, y68-76 row2 icon+label, y89-97 row3) are all in text or
  icon regions — the achievable ceiling under the font constraint.
