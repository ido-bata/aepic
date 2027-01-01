# ADR-0002: クレート構成

- Status: accepted
- Date: 2026-12-04

## Context

元設計書は `aepic-sys` / `aepic-core` / `aepic-panel` / `aepic-build` / `aepic-cli` の 5 クレート分割を提案している。目的は SDK 依存コードと SDK 非依存コードの分離、公開 API 面の最小化、AI エージェントが触れる面の限定である。

## Decision

5 クレート案を責務境界として採用する。ただし初期化時点では**空クレートや仮 API を作らない**。現時点で workspace に存在するのは SDK 非依存で実装可能な `aepic-cli`（`doctor` のみ）だけであり、残りは対応する Spike/Issue で初めて追加する。クレート名・公開面は Spike の検証結果（特に `aepic-sys` の bindgen 対象範囲）を受けて確定する。

## Consequences

- SDK を持たない環境でも `cargo build --workspace` / `cargo test` が通る状態を維持できる。
- `aepic-core` の公開 API 名はまだ仮であり、Spec/Issue で検証してから確定する。未検証の API を完成品として配置しない。
- crate を跨ぐ変更は Issue の scope に応じて分割し、依存方向（`cli`/`build` → `core`/`panel` → `sys`）を保つ。
