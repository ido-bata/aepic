# ADR-0008: TS 補完ブリッジの境界

- Status: accepted（設計方針。実装は Spike C）
- Date: 2026-12-04

## Context

AEGP に存在しない、または極端に冗長な操作を TypeScript（`types-for-adobe` 型）で補完し、Rust へ型安全に露出する必要がある。一方で「原則 AEGP で書き、SDK 非対応領域のみ TS へ逃がす」という判断基準を利用者（と AI）に強制したい。

## Decision

- 補完対象は JSON シリアライズ可能な入出力に限定し、`scripts/helpers.ts` の export 関数から `src/generated/scripts.rs` を自動生成する（元設計書 §4.4）。
- `src/generated/` は自動生成・Git 管理外とし、手編集を禁止する。編集対象は `src/ui.rs` / `src/actions.rs` / `src/logic.rs` / `scripts/helpers.ts` / `tests/` に限定する（テンプレート `AGENTS.md` に明記）。
- 実行時は `AEGP_ExecuteScript` 経由でバイナリ埋め込みスクリプトを呼び、返却 JSON を `serde` で `Result<T, ScriptError>` にデシリアライズする。
- TS の ES3 変換・型境界・`types-for-adobe` の互換性は未検証仮説であり、Spike C の spec（[../specs/spike-c-ts-bridge-and-end-to-end.md](../specs/spike-c-ts-bridge-and-end-to-end.md)）で検証する。

## Consequences

- 境界の型契約は spec/Issue で管理し、生成コードの差分を人手 review しない（生成物は再現可能）。
- TS を使うのは SDK 補完に限定し、ドメインロジックは Rust（`logic.rs`）に置く。これにより L1（AE 不要）で大半を検証できる。
