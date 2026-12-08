# Foundation bootstrap — 証跡（2026-12-04）

`aepic-foundation.md` の Foundation 完了条件に対する初期化の記録。日常運用の正本は `AGENTS.md`・`docs/`・GitHub Issues/PR であり、本書は初期化時点の evidence snapshot である。

## 適用した上流正本

- `rebuildup/aude-skills` **v0.15.3**（最新正式 Release、2026-12-03 公開）
  - tag: `v0.15.3` / commit: `43d6393ba5bc2fe62df3123ccea9492ce51c4b04`
  - 適用文書: `PROMPT.ja.md`、`constitution/CONSTITUTION.md`、`organization/profiles/release-driven-solo.md`、関連 Skill
- vendored Skills（`skills-lock.json` に ref/commit/hash を記録）:
  - `rebuildup/aude-skills@v0.15.3` 19 skills
  - `mattpocock/skills@v1.3.2`（commit `d1478fcb`）: diagnosing-bugs, code-review
  - `rebuildup/writing-skills@release-0-6-0`（commit `15b4c083`）: writing-discipline
  - 採否の全記録: [../adr/ADR-0007-skill-selection.md](../adr/ADR-0007-skill-selection.md)

## Repository / Git

- URL: https://github.com/ido-bata/aepic （public、作成時点で存在せず新規作成）
- bootstrap commit（`main`）: `bbbc89b7d3cd541a64c5274df10561181d1db3aa`
- release 統合線: `release-0-1-0`（v0.1.0、Milestone `v0.1.0` と対応）
- `main` ruleset `protect-main`（id 28739874, active）: PR 必須・review thread resolution 必須・approval 数 0・force push / deletion 禁止
- repository merge settings 実測: `allow_merge_commit=true` / `allow_squash_merge=false` / `allow_rebase_merge=false` / `delete_branch_on_merge=true`
- 初回 bootstrap は profile の bootstrap 例外として `main` へ直接 commit。以降の delivery は ticket branch → `release-0-1-0` → release PR（explicit authorization 必須）の経路のみ

## Issues / PR（delivery の実測）

- Issues: #1 Spike A, #2 Spike B, #3 Spike C, #4 テンプレート&CLI（Milestone v0.1.0）、#5-#8 Post-PoC backlog、#9 CI 修復（closed）
- Issue dependency（GitHub issue dependencies API で設定、実測 `blocked_by`/`blocking` カウントで確認）: #2←#1, #3←#1/#2, #4←#1/#2/#3, #5-#8←#4
- PR #10（`9 -> release-0-1-0`）: CI green 確認後に merge commit `a91b2f5` で landing、Issue #9 を明示 close、branch 自動削除。ticket lifecycle（branch→commit→push→PR→merge commit→Issue close→cleanup）を実測で完走

## 実行コマンドと結果

| 確認 | コマンド | 結果 |
| --- | --- | --- |
| toolchain 固定 | `mise install --locked`（fresh clone `/tmp/aepic-fresh`） | 成功（mise.lock commit 済み、rust 1.90.0 + bun 1.4.5） |
| SDK 非依存検証 | `mise run validate:fast`（fresh clone） | 成功: cargo fmt/clippy/test 3 tests pass、skills-lock 22 skills、public-boundary 90 files scanned |
| 統合検証 | `mise run validate:integration`（fresh clone） | 成功: release build 完了 |
| 環境診断 | `cargo run -p aepic-cli -- doctor` | AE 2026 検出、SDK 未検出を正しく報告（exit 1、想定どおり） |
| worktree lifecycle | `mise run worktree:setup` / `teardown`（一時 worktree） | `.worktree.env` に branch 由来 PORT を生成、teardown 完走、worktree 削除済み |
| CI | GitHub Actions `ci` workflow | PR #10 で green。bootstrap push 時の初回 run は rustfmt/clippy 未導入で failure → Issue #9 / PR #10 で修復済み |
| 公開境界 | `bun scripts/check/public-boundary.mts` | 90 tracked files 走査、SDK 資産・秘密・個人パスの混入なし |

## 設定実測

- repo visibility: public、default branch: `main`
- ruleset / merge settings: 上記「Repository / Git」参照
- CI trigger: `pull_request`（全 branch）+ `push` to `main`（post-merge 軽量確認）。concurrency cancel-in-progress、timeout 20min
- SDK/AE 依存検証は generic CI に載せない（`quality/profile.json` の stage 分離。ADR-0004）

## 未実施項目・blocker・deviation

- **未実施（意図的）**: Spike A/B/C・テンプレート/CLI の製品機能実装（foundation の対象外。Issue #1-#4 に spec・受入条件・依存を記録済み）
- **未実施（環境制約）**: AE 実機での SDK 解決・パネルロード・L2 E2E。ローカルに AE SDK が未導入のため `aepic doctor` が SDK NOT FOUND を報告。AE 本体（2026）は検出済み。SDK 入手後に Spike A で実施
- **Deviation**: release planning を Linear ではなく GitHub Milestone + docs/release.md で代替（public OSS が個人 planning 基盤を必須条件にしないため。ADR-0006）
- **Deviation/制約**: GitHub ruleset は PR head branch pattern を直接制約できないため、`main` への release 以外の経路の排除は merge executor / 運用規約（AGENTS.md・github-delivery Skill）側の preflight に依存する。`base == main` かつ `head == current release-*` でない PR は merge を拒否する規約を正本化済み
- **既知の制約**: `skills-lock.json` の `computedHash` 再計算照合は `check/skills-lock.mts` では構造・存在検査まで。完全な hash 照合は `bunx skills install --frozen-lockfile`（CI で実行）に依存
- **ライセンス調査の残件**: `MIT OR Apache-2.0` は依存候補（cpui/gpui 系 Apache-2.0、objc2/bindgen MIT OR Apache-2.0、types-for-adobe 要確認）との整合で採用。CPUI 系の最終選定と `types-for-adobe` の license 確認は Spike B/C の Issue に検証項目として記録
