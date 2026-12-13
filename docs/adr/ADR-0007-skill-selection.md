# ADR-0007: Agent Skills の選定

- Status: accepted
- Date: 2026-12-04
- 採用基盤: `rebuildup/aude-skills`。初期化は **v0.15.3**（commit `43d6393ba5bc2fe62df3123ccea9492ce51c4b04`）、2026-12-13 に **v0.17.1**（tag `v0.17.1`、commit `a62e7fe6925d562abbb9c050d168265e5b6a9a3f`）へ更新。`PROMPT.ja.md`・`constitution/CONSTITUTION.md`・`organization/profiles/release-driven-solo.md` に従って初期化した。

## Context

aude-skills の skill-selection に従い、project の能力判定（`catalog/capabilities.tsv`）から必要な能力を選び、候補を評価して project-local に `--copy` 導入した。導入実体は `.agents/skills/`、記録は `skills-lock.json`（commit 済み）。

## 採用（22 skills）

| source @ ref | skills |
| --- | --- |
| rebuildup/aude-skills @ v0.17.1 | github-delivery, agent-recovery, parallel-orchestration, quality-gate, design-refinement, engineering-decisions, correctness-assurance, code-naming, system-quality, security-maintenance, security-audit, agent-delivery-estimation, onboarding, interaction-discipline, policy-evaluation, debug-execution, worktree-workflow, skill-selection, sandbox-runtime |
| mattpocock/skills @ v1.3.2 | diagnosing-bugs, code-review |
| rebuildup/writing-skills @ release-0-6-0 | writing-discipline |

`system-quality` は他 Skill の `metadata.requires-skills` 依存として必須。`debug-execution` は AE 実機 GUI 検証で必要。`worktree-workflow` / `sandbox-runtime` / `parallel-orchestration` は複数 worker 開発を前提とするため採用。

## 不採用と理由

- `secrets-management` / `linear-release-control`: 個人 Infisical・Linear 前提であり public OSS の必須条件にしない（[ADR-0006](ADR-0006-delivery-model.md)）。
- `herdr-runtime` / `supervisor-boundary` / `orca-frontend`: Herdr/Orca を導入しないため。
- `natural-japanese`: review_depth=skimmed、かつ lint が uv/Python を要求し house rule（新規 `.py` 禁止）と衝突。
- `modern-web-guidance`（web-platform）: ブラウザ UI を持たない（TS は ExtendScript ビルド時のみ）。
- `design-discipline` / `design-intent` / `composition-review` / `visual-review`: UI は CPUI による plugin 内描画であり、テンプレートの最小 UI 設計時に再評価する。foundation 段階では不採用。
- `tdd`（cursor/plugins pstack）: `manual` invocation で trigger が広く、test 基盤が `cargo test` に限定される現段階では費用対効果が低い。test 文化が必要になった時点で再評価。
- `motion-design` / `platform-cloudflare` / `platform-vercel` / `framework-react` 等: 該当 platform/framework なし。
- router 系（`using-superpowers` 等）: aude-skills の skill-selection が router の pack 導入を禁止。`AGENTS.md` が唯一の dispatcher。

## Consequences

- Skill の追加・更新は `bunx skills update` → diff を PR review。直接編集しない。
- `skills-lock.json` の `computedHash` と vendored file の一致は `bun scripts/check/skills-lock.mts`（構造・存在検査）と、必要に応じ `bunx skills install --frozen-lockfile` で確認する。
- 上記以外の能力が必要になった場合は skill-selection の手順で再評価し、本 ADR を更新する。
