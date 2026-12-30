# 作例プロジェクト（issue #152）

`assets/` の比較画像を生成した動作確認済み scaffold プロジェクト。
各ディレクトリは `aepic new` の出力をそのまま複写し、プラグイン識別子だけを
`AEpic_*` 系に改名したもの。ビルド成果物（`target/`、`node_modules/`、
`dist/`、キャプチャ BMP、`.gitignore`）は除外し、`src/generated/` は
snapshot として同梱する（`examples/layerbatch` と同じ扱い）。
scaffold 付属の `AGENTS.md` は root dispatcher との衝突を避けるため除外した。

`Cargo.toml` の aepic-* 依存は scaffold 既定の crates.io version 指定に
`path = "../../../../../crates/<crate>"` を併記してある。scaffold が生成する
`.cargo/config.toml` の `[patch.crates-io]` はカレントディレクトリ基準でしか
解決されないため、リポジトリ内のどこから `cargo` を起動しても本ツリーの
crates を指すよう manifest 側の path 指定に置き換えた（未公開の 0.5.0 を
crates.io から引かないための措置）。

| ディレクトリ | 対応パネル | キャプチャ試験 |
| --- | --- | --- |
| `preview/` | プレビュー 見出し＋トランスポート行 | `cargo test preview_header_capture` |
| `properties/` | プロパティ（空状態） | `cargo test properties_panel_capture` |
| `compview/` | コンポジションビューア プリセット領域 | `cargo test compview_cards_capture` |

## 再現手順

```sh
cd samples/<name>
bun install        # tsc / build.rs の TS パイプライン用（初回のみ）
cargo test         # 画面外キャプチャ試験。<name>.bmp をカレントに出力
```

各試験は CPUI 0.1.4 の `Offscreen` で等倍（scale=1.0）レンダし、
`before.bmp` / `after.bmp`（および `playing.bmp` など状態別）を
トップダウン BMP で書き出す。`src/ui.rs` の冒頭コメントに、対象領域の
native 座標とキャンバス寸法の対応を記してある。ヒットテスト領域も
試験内で検証している。

## 注意

- これらは AE 純正パネルの**外観再現デモ**であり、実際の AE 操作を
  行うプラグインではない。`examples/` のリファレンスプラグインとは
  目的が異なるため本ツリーに置く。
- 文字グリフ差は CPUI 0.1.4 画面外レンダのフォント制約による既知の
  残差で、`assets/*/MEASUREMENTS.md` に計測値を記録している。
