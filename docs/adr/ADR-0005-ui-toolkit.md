# ADR-0005: UI ライブラリは DEEIX-AI/cpui（0.1.x 系）を採用する

- Status: accepted（Spike B で確定）
- Date: 2026-12-04（2026-12-13 改訂: Spike B 実機検証の結果を反映）

## Context

元設計書は UI に `cpui` / `cpui-render` を想定するが、(a) Zed 系の `gpui`（Apache-2.0）と独立系の `cpui`（DEEIX-AI/cpui、Apache-2.0）が存在し名称が紛らわしい、(b) いずれも `winit` 前提で AE の親 `NSView` への直接埋め込み API が未確認、(c) オフスクリーン描画→`CALayer` 転送の経路が未実証、という未検証事項がある。

## Decision

Spike B（Issue #2、AE 2027 / macOS Apple Silicon 実機）で `cpui` / `cpui-render` **0.1.4**（`github.com/DEEIX-AI/cpui`、Apache-2.0）を採用すると確定した。採用条件はいずれも実機で確認済み:

- license は Apache-2.0 でプロジェクトの `MIT OR Apache-2.0` と互換
- `Offscreen`（`new_transparent`）＋ `Context::frame` の公開 API だけでオフスクリーン描画と入力注入口が成立し、**patch/fork は不要**
- 描画結果は `0xAARRGGBB` ピクセル → `CGImage` → `CALayer.contents` 転送で AE パネル内に表示できた
- キーイベントは IME 非活性時に `nextResponder` へ転送され、Cmd+Z が AE 本体の undo として作用することを実機確認した（Space を含む他キーも同一経路）

実装上の注意点（`aepic-panel` に実装済み）:

- `Offscreen::new` は白背景の renderer を作り `Context` が背景を一度しか同期しないため、リサイズ後のターゲットが白く残る。`Offscreen::new_transparent` を使い、未描画ピクセルは `NSView` layer の背景色（`Theme::dark().background` 相当）に合成する。
- `cpui` は 0.1.x の初期リリースで API が流動的。更新時は `Cargo.lock` の版固定と `aepic-panel` のコンパイルで検知する。
- Zed 系 `gpui` ではなく独立系 `cpui`（DEEIX-AI）を選んだ。`gpui` は Zed エディタ本体との結合が強く、`App` trait + `Context`/`Offscreen` という本用途に必要な境界が `cpui` 側でそのまま公開されていたため。

## Consequences

- `aepic-panel` は `cpui` 0.1.x の `App` / `Context` / `Offscreen` API に依存する。テンプレートの `ui.rs` はこの境界（`PanelBackend` 相当）を介して UI を差し替え可能に保つ。
- ライセンス調査は Spike B で完了（Apache-2.0、[ADR-0001](ADR-0001-license-and-public-boundary.md) と互換）。
