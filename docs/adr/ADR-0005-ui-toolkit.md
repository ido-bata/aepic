# ADR-0005: UI ライブラリ（CPUI 系）の採用は Spike B で確定する

- Status: accepted（仮採用・検証条件付き）
- Date: 2026-12-04

## Context

元設計書は UI に `cpui` / `cpui-render` を想定するが、(a) Zed 系の `gpui`（Apache-2.0）と独立系の `cpui`（DEEIX-AI/cpui、Apache-2.0）が存在し名称が紛らわしい、(b) いずれも `winit` 前提で AE の親 `NSView` への直接埋め込み API が未確認、(c) オフスクリーン描画→`CALayer` 転送の経路が未実証、という未検証事項がある。

## Decision

UI ライブラリの最終選定は Spike B の検証結果で確定する。現時点では「immediate-mode・CPU 合成で GPU コンテキストと競合しない」という要件を満たす CPUI 系を第一候補とし、以下を採用条件とする:

- license が `MIT OR Apache-2.0` と互換
- オフスクリーン描画結果（`IOSurface`/ピクセルバッファ）と入力注入口を、patch/fork 最小限で露出できる
- AE の Cocoa メインランループと共存できる

patch/fork が必要な場合はその範囲と保守方針を Issue/ADR に記録する。Spike B で成立しない場合は代替（自前の薄い描画層等）を `design-refinement` で再検討し、決定を本 ADR の改訂または後続 ADR で記録する。

## Consequences

- `aepic-panel` の公開 API は UI ライブラリ確定まで仮とし、テンプレートの `ui.rs` が特定実装へ依存しない抽象を優先する。
- ライセンス調査は Spike B の完了条件に含める（依存追加時の確認義務、[ADR-0001](ADR-0001-license-and-public-boundary.md)）。
