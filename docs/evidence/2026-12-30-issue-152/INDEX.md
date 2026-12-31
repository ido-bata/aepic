# AE 純正パネルの等倍再現記録（issue #152）

> 基点 `release-0-5-0 @ 980b897`。保存済み AE 2026 純正パネル画像
> （`main3.png`、日本語ロケール、1366×857）から、周囲の余白ごと切り出した
> 領域を既存 aepic 部品で再現し、未補正レンダと等倍で比較した記録。
> 画像は `assets/` 以下。ローカルパスではなく本ツリーの blob URL で閲覧できる。

## 再現したパネル

| パネル | 切出し | 状態 | meanDiff | 主な残差 |
| --- | --- | --- | --- | --- |
| プレビュー 見出し＋トランスポート行 | 253×47 px | 停止／再生 | 2.45 | 全文字グリフ（後述のフォント制約） |
| プロパティ（選択なし） | 253×104 px | 空状態 | 4.17 | 全文字グリフ（同上） |
| コンポジションビューア 新規コンポジション | 350×75 px | プリセット領域 | 0.03 | なし（px>10 の差分 0） |

いずれも CPUI 0.1.4 の画面外キャプチャで `native | aepic` を同一ピクセル
寸法で並べた `compare-*-1to1.webp`（ロスレス WebP）を主証跡とし、
`compare-*-2x.webp` を拡大確認用、`diff-amplified*.webp` を差分強調、
`native-*.webp` を純正切出し、`MEASUREMENTS.md` を px 計測値として同梱する。

> 計測の訂正: 初版はオフスクリーン BMP を下から読む向きでデコードしており、
> aepic 側レンダが上下反転した比較画像・過大な meanDiff（プレビュー 9.57）
> になっていた。BMP は top-down（負の高さ）で格納されるため、正しい読みで
> 再生成した。真の meanDiff は上表の値（プレビュー 2.45、プロパティ 4.17、
> コンポジションビューア 0.03）。プロパティは縦方向にほぼ一様なため
> 反転の影響が小さく 4.84→4.87 に留まった。
>
> 監査差し戻し対応（比較基点 `9044129`）: 作例を固定 canvas 描画から
> 再利用部品構成へ作り替え、当たり判定を実描画矩形と一致させた
> （プレビューはボタンごとの canvas、プロパティは行ごとの
> `children_with_response`＋ビットマップアイコン、コンポジション
> ビューアは `ui.overlay`＋`ui.image` のカード実矩形）。コンポジション
> ビューアのプリセットカードは枠バンドの近似描画をやめ、枠・角丸・
> 図版・AA 縁を含む純正切出し画像そのものを `ui.image` で貼る方式に
> 変えたため、視覚差は実質 0 になった。meanDiff は合否指標ではなく
> 差分位置の確認用。

## 視覚受入の見方

- `compare-*-1to1.webp` は左が純正・右が aepic の等倍並置。セパレータ・
  余白・アイコン形状・配置は一致しており、差は文字のグリフ形状に集中する。
- 文字差の原因は CPUI 0.1.4 画面外レンダがプラットフォームフォントを使い、
  AE のフォントを適用できない既知の制約。幾何・寸法・色・セパレータは
  一致しており、これが現行構成での到達天井。
- プロパティの右端リット帯は純正が共有ドックセパレータを覆わない
  （y7 付近で全値に立ち上がるランプ）ことを計測し、aepic 側も y7 開始に
  合わせた。これでセパレータ行の差分は 0 になった。

## 作例（動作確認済み）

再現は scaffold プロジェクトの `src/ui.rs` が既存の再利用部品で AE 純正の
見た目を組み、`src/offscreen.rs` の画面外試験が等倍 BMP を書き出す方式。
構成は「大きな背景 canvas＋小さな部品」に分かれており、プレビューは
ヘッダ canvas＋5 個のトランスポート canvas、プロパティは行ごとの
`ui.row().children_with_response()` と `ui.image` アイコン、コンポジション
ビューアは背景 canvas＋3 枚の `ui.overlay(Place::At)` カード画像。
各部品の response 矩形がそのまま当たり判定になり、ヒットテスト用の
クリック判定（整列・オーディオ・エフェクト&プリセット、
プレビューの各トランスポートボタン、コンポジションビューアの各プリセット
カードと余白の非発火）を試験内で確認済み。実 SDK ビルド・署名検証済み。
作例本体は
[`samples/`](samples/README.md) に scaffold ソース一式を同梱
（`preview` / `properties` / `compview`。Starter 反映は別途）。

## 反映に向けた計測値（同用途部品・既定値の検討材料）

再現で確定した AE 純正の論理寸法。スケール判定と `ThemeMetrics`
（`crates/aepic-core/src/host_settings/resolution.rs`）への対応を記録する。
個別配置は本件（#152）、複数の同用途で再現した既定値の差は #149 の範囲。

### スケール判定（px ≈ pt の根拠）

- `main3.png` は 1366×857。高さ 857 は奇数で、2× Retina 取得が与える
  偶数寸法と合わない → 1×（論理=画素）の可能性が高い。
- AE 純正テキストの実測キャップ高は約 9.5〜10 px。2× なら論理約 5 pt で
  AE の UI 文字（約 10 pt）として小さすぎる → 1× と整合。
- したがって以下の px 値はほぼ AE の論理 pt とみなせるが、確定は
  #93 の実機計測待ち。#149 で既定値へ反映する際の入力値として保持する。

### 計測値 → ThemeMetrics 対応（scale=1 前提の候補値）

| 対象 | AE 実測 | 現行既定 | 対応フィールド |
| --- | --- | --- | --- |
| 本文/行テキスト | Font::ui(9.5) 相当 | font_size_base 13 / small 11 | `font_size_*` |
| タブ/見出し | Font::ui(10.0) 相当 | font_size_large 15 | `font_size_large` |
| 行ピッチ（プロパティ） | 約 20〜21 px | row_height 24 | `row_height` |
| 左ラベル列 | x9〜10（padding≈9） | panel_padding 12 / spacing 8 | `panel_padding`, `spacing` |
| パネル背景 | rgb 29（0x1d1d1d） | Dark fallback bg 0x333333 | `colors.background`（実行時は AE 値で上書き） |
| 行区切り | 1〜3 px の薄いセパレータ | `list_row` は区切りを描かない | ウィジェット構造（#149 検討） |

### 注意

- 色は実行時に AE ホスト設定から解決されるため既定値の変更対象外。
  上表の背景色はオフスクリーン既定（フォールバック）の話であり、
  実機では `native.panel_background` が優先される。
- `list_row`・`label_chip` 等の寸法は `snapshot.metrics` を参照するため、
  既定値を変えると全パネルの行高・文字・余白が一括で変わる。#149 で
  複数パネルの同一差分を確認してから適用するのが安全。

## Starter テンプレートへの反映

作例で確立した構成を `crates/aepic-cli/template/` へ反映した。

- **Components（`src/catalog.rs`）**: 「Operations」セクションを追加。
  関連操作を 1 枚の `ui.card` にまとめ、各操作は独立した
  `ghost_button`（AE パネルの操作群クラスタと同じ配置）。
  「Preset cards」セクションを追加。`ui.grid` の自動段組みに
  `ui.card`＋`ui.image`（同梱 `sample.png`）＋キャプションを並べ、
  カード全体（画像含む）が 1 つのクリック対象になる
  （`children_with_response` の response 矩形=描画矩形）。
- **Labels（`src/ui.rs`）**: レイヤー一覧に `Selected layers`
  セクション見出しを追加し、空状態でも `list_row` の整列行
  （「No layers selected」）を表示。見出しと行の整列が
  充填時と同じになる。
- ホストのドック枠・スクロールバーはテンプレート側で描画していない
  （CPUI/ホスト側の領域）ため重複なし。絶対寸法の換算は #149 で保留。

### 3幅での実操作確認

`catalog::tests::operation_group_and_preset_cards_work_at_three_widths`
が 230/360/640 px の 3 幅で、スクロール後の操作群ボタンとプリセット
カードの実クリック（response 矩形→状態遷移）を確認する。
既存の `fit_modes_...` 試験はコンテンツ増加で固定スクロール量が
合わなくなったため、矩形が viewport に入るまでスクロールする
`reveal` ヘルパへ置き換えた。`aepic new` で生成した実プロジェクトで
`cargo test` 23 件全て合格、`cargo clippy --all-targets` 合格。

反映後の Components ビュー（画面外レンダ、上端/下端）:

| 幅 | 上端 | 下端（Operations＋Preset cards） |
| --- | --- | --- |
| 230 | ![c230t](assets/starter/components-top-230.webp) | ![c230b](assets/starter/components-bottom-230.webp) |
| 360 | ![c360t](assets/starter/components-top-360.webp) | ![c360b](assets/starter/components-bottom-360.webp) |
| 640 | ![c640t](assets/starter/components-top-640.webp) | ![c640b](assets/starter/components-bottom-640.webp) |

## 残る視覚差・未着手

- 文字グリフはフォント制約により完全一致しない（上記）。
- コンポジションビューアは背景・スクロールトラック・3 枚のプリセット
  カードを、枠・角丸・内部図版・AA 縁を含む純正切出し画像として
  `ui.image` で再現済み。px>10 の差分は 0。
- プロジェクト／タイムライン等のデータ密集パネルは、保存画像が空状態の
  ため構造再現の参照が不足。充填状態の純正キャプチャが得られ次第、同じ
  手順で等倍比較を追加する。
