# ADR-0004: 検証戦略（L1 / L2 の分離）

- Status: accepted
- Date: 2026-12-04

## Context

元設計書 §5.4 は `test --unit` → `build --link` → `test --e2e` の一律順序を想定していたが、foundation の方針では「通常 ticket に一律のフルビルド/実機 E2E を要求しない」ことが求められた。AE 実機検証はネイティブ境界の成立など代替不能な箇所と freeze 後のリリース検証に配分する。

## Decision

検証を stage ごとに分け、project-local の `quality/profile.json` に compile する:

- **worker gate**: `mise run validate:fast`（SDK 非依存の fmt/clippy/test + repo 衛生検査）
- **ticket integration gate**: `mise run validate:integration`（fast + SDK 非依存 crate の release build）
- **release gate**: `mise run validate:release`（freeze 対象 SHA での統合検証 + 実機 E2E/署名確認）

L2（`ae-a8n` + `ae-devtools` による実 AE 検証）は製品要件として維持するが、実行は「ネイティブ境界の成立に必要な箇所」と「release candidate freeze 後」に限定する。CI は SDK 非依存の検査のみを generic runner で実行し、SDK/AE 依存検証を共通 CI に載せない。未実施の検証は PASS にせず、evidence に明示する。

## Consequences

- SDK/AE を持たない参加者・CI でも意味のある開発・テスト・静的検証経路が成立する。
- 実機検証のコストを release 候補に集約し、ticket ごとの AE 再起動コストを避ける。
- 検証 stage の対応は `quality/profile.json` の `change_type_to_verification` が正本。profile と実コマンドが乖離したら同じ ticket で修正する。
