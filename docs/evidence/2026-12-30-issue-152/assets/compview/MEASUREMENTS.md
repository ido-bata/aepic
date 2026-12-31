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

## Preset cards — self-painted parts (no native pixels shipped)

監査指摘により、純正切出し画像の同梱はやめた。カードは aepic 自身の
部品で構成する: 背景 canvas（パネル背景＋スクロールトラックの実測
rgb）＋ `ui.overlay(Place::At)` 上の `ui.card` 3 枚。各カードは
`ui.card`（角丸・枠・影）と自作サムネイル canvas（`paint_thumb`、
3 種のモチーフ: バー積層／斜め分割／2×2 タイル）だけで描く。
クリックで選択状態になり枠がアクセント色に変わる（視覚状態）。

ネイティブの枠バンド構造（上記の計測値）は再現の参照として残すが、
出荷コードには純正由来のピクセルを一切含めない。

Card placements (canvas px, card bounds = hit region):

| card | placement | size |
| --- | --- | --- |
| left preset | x8, y4 | 100×64 |
| right top preset | x240, y4 | 100×16 |
| right bottom preset | x222, y20 | 118×48 |

## Residual

カード内部図版と枠の微細な帯構造は自作モチーフのため純正と一致しない。
現行スコアは「比較 metrics」節を参照。差分の大半はカード内部（旧版で
純正切出しを貼っていた領域）に集中し、背景・トラック・配置・当たり判定は
一致する。これは監査が求めた「素材化ではなく構成の再現」の意図的な差。

## Hit-region verification (offscreen test)

`compview_cards_capture` asserts each card's response rect equals its
drawn bounds and that clicks on the scrollbar track, the gaps/margins
fire nothing while clicks inside each card fire exactly that card —
replacing the previous single-canvas x-only `press()` that ignored y
and fired on vertical margins. Selection paints an accent border
(pixel-diff asserted) and re-clicking deselects.

## Comparison metrics (350×75)

- meanDiff 26.02, px>30: 13176/26250（自作サムネイル導入後）。
- 内訳: カード内部図版と枠バンドの差が支配的。背景 rgb(14,14,14)、
  トラックの 1 px カラム、カード配置は一致。
- 旧版（純正切出し画像を `ui.image` で貼付）は meanDiff 0.033 だったが、
  監査で「貼り付けは構成の再現ではない」と差し戻されたため撤去した。
  meanDiff は合否指標ではなく差分位置の確認用。
