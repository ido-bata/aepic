# Starter コンポーネント集の視覚・操作改善記録（issue #155）

> 基点 `release-0-5-0 @ 6694c278`。#154 で統合済みの Starter
> コンポーネント集（catalog）に対する、監査指摘の残件を既存 CPUI
> 部品だけで修正した記録。画像は `assets/` 以下のロスレス WebP で、
> `aepic new` 生成プロジェクトの `Offscreen` レンダ（scale 1.0、
> 720pt 高）をそのまま保存したもの。

## 修正内容（`crates/aepic-cli/template/src/catalog.rs` のみ）

| 指摘 | 対応 |
| --- | --- |
| `op` カウンタが 0 始まりで未操作でも「Last: Apply」と出る | `op: Option<usize>` に変更。未操作時は「Last: —」、初回押下後だけ操作名を表示 |
| Fields の値と項目名の距離が広い | 値を固定幅 72 の右揃え列にし、単位を直後に置く。パネル幅に依らず項目名との距離が一定 |
| Select / media の後置ラベル | 「Density」「Fit」「Count」をコントロールの前に移し、ラベル・入力・単位を近接配置 |
| 全幅スライダー | 行を `max_w(360)` に制限。230/360/640 で幅が伸び、640 では頭打ち |
| 同種説明の反復 | セル副題「auto-fit」×6、行折返しの説明文、disabled の説明文を削除。機能する短い注記（grid の auto-fit、fit ごとの注記、Empty state の導入）は残す |
| fit-select 試験が行全体の幅を測っていた | `catalog_fit_select` の rect を `ui.select().response()` の実入力矩形に変更。ラベル余白のクリックが選択を開かないことを実矩形で保証 |
| gap クリック試験が `continue` でスキップし得た | 横（カード間）・縦（カード行下）の隙間を走査し、画面内に無ければスクロールして探す。3幅すべてで実際に隙間へクリックが着弾することを確認（見つからなければ panic） |

640px での大きな空白は、Fields の右揃え伸張・全幅スライダー・
後置ラベル行の `w_fill` が主因であり、上記の固定幅化・上限・
前置ラベルで解消した。グリッド・カード・カウンタ・スクロール・
ラベル行の既存挙動とホストテーマ色は変更していない。

## 画像一覧（各 720pt 高、scale 1.0）

| 状態 | 230 | 360 | 640 |
| --- | --- | --- | --- |
| 上部（Widgets） | `top-230.webp` | `top-360.webp` | `top-640.webp` |
| Operations 未操作（Last: —） | `operations-before-230.webp` | `operations-before-360.webp` | `operations-before-640.webp` |
| Operations 操作後（Last: Duplicate） | `operations-after-230.webp` | `operations-after-360.webp` | `operations-after-640.webp` |
| Presets 未選択 | `presets-230.webp` | `presets-360.webp` | `presets-640.webp` |
| Presets 選択後（アクセント枠） | `preset-selected-230.webp` | `preset-selected-360.webp` | `preset-selected-640.webp` |

## 操作試験

`aepic new` 生成プロジェクトで `cargo test` 30/30 合格、
`cargo clippy --all-targets` 警告 0。catalog の offscreen 試験が
3幅で次を確認する。

- スライダーが幅に応じて伸びパネル内に収まり、クリックで値が変わる
- fit select を実際の選択 UI（ポップアップ）で 3 モード切替、
  プレビュー画素が 3 者すべて異なる
- 操作ボタンは個別の当たり判定を持ち、押したボタンだけが記録される
- プリセットカードは幅に応じて再配置され重ならず、選択は枠の
  視覚状態として現れ、再クリックで解除・他カードで移動する
- カード間・行下の隙間クリックは選択を変えない（3幅で着弾を確認）
- カウンタのリセットとスクロールに追従する当たり判定

## 残件

- 実機（AE 内）での見た目確認は #93 の実機経路成立待ち。
  本記録の画像は CPUI 画面外レンダであり、実機フォント・
  スケーリングとは一致しない。
- 絶対寸法・共通既定値の調整は #149 の範囲。
