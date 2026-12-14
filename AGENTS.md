# aepic — root contract（dispatcher）

このファイルは短い入口である。詳細規則はここに複製せず、各Skill・Spec・ADR・Issueを正本として参照する。

## プロジェクトの目的と境界

- `aepic` は、After Effects 向け AEGP＋ドッキングパネル型プラグインを bolt-cep 相当の DX で開発するための Rust フレームワーク兼テンプレート基盤（Public OSS、`ido-bata/aepic`）。
- macOS Apple Silicon 優先の PoC 系譜。エフェクトプラグイン（PF）は対象外。v0.3.0 は Starter Experience（`aepic new` が実用 App＋Components catalog を生成）。詳細は [docs/aepic-design-v0.1.md](docs/aepic-design-v0.1.md)（要求の原文保存）と [docs/specs/](docs/specs/)（受入条件の正本）。
- Adobe AE SDK のヘッダ・生成済み FFI バインディングはリポジトリ・テンプレート・配布物に**同梱しない**。各利用者のローカル SDK を `aepic doctor` / `AESDK_ROOT` / `~/.config/aepic/config.toml` で解決する。

## 正本の所在

- released / 統合済み source: `main`
- 現在の release 統合線: `release-0-3-0`（v0.3.0）
- durable な作業単位・受入条件・依存関係: GitHub Issues（Issue dependency が canonical）
- review / 統合 evidence: GitHub Pull Requests
- 設計判断: [docs/adr/](docs/adr/)、要求: [docs/specs/](docs/specs/)
- release planning: [docs/release.md](docs/release.md)（Linear は本 repo では不使用。ADR-0006 参照）

## Bootstrap / validation の入口

```sh
mise install            # pinned toolchain (Rust + Bun)
mise run validate:fast  # worker/ticket 向け高速 gate
mise run validate:integration
mise run validate:release
cargo run -p aepic-cli -- doctor   # SDK / AE / tooling 診断
```

worktree を使う場合は作成・削除時に `mise run worktree:setup` / `mise run worktree:teardown` を通す（frontend 非依存。[.config/wt.toml](.config/wt.toml)）。

## 作業の始め方（delivery）

- 1 top-level Issue = 1 durable ticket branch。branch 名は **Issue 番号のみ**（`<issue-number>`）。
- 最初の meaningful commit を直ちに remote へ publish し、head SHA 一致を確認してから PR を作る。active なら Draft、readiness 条件を満たせば Ready。
- independent ticket PR の base は target release branch（現在は `release-0-3-0`）。hard dependency がある場合は immediate predecessor branch を base にする stacked PR。
- ticket PR は merge commit のみで landing し、landing 後に Issue を明示 close・安全なら branch 削除する。
- `main` への統合は `release-0-3-0 -> main` の release PR のみで、**explicit user authorization が必須**。詳細は [github-delivery](.agents/skills/github-delivery/SKILL.md) Skill。
- Issue / PR / docs は日本語、source code・commit message は英語。

## Skill の使い分け（能力 → 担当）

| 能力 | 担当（`.agents/skills/` 配下） | 使う場面 |
| --- | --- | --- |
| delivery / Issue・PR・release | [github-delivery](.agents/skills/github-delivery/SKILL.md) | branch・PR・landing・release PR |
| 復旧 | [agent-recovery](.agents/skills/agent-recovery/SKILL.md) | 中断・checkpoint からの再開 |
| 並行委譲 | [parallel-orchestration](.agents/skills/parallel-orchestration/SKILL.md) / [sandbox-runtime](.agents/skills/sandbox-runtime/SKILL.md) | 複数 worker への分解・委譲 |
| 品質 gate | [quality-gate](.agents/skills/quality-gate/SKILL.md) | 検証 level・gate・CI の判断と実行 |
| 全体品質 | [system-quality](.agents/skills/system-quality/SKILL.md) / [code-naming](.agents/skills/code-naming/SKILL.md) / [correctness-assurance](.agents/skills/correctness-assurance/SKILL.md) | 実装・追加・変更時の責務・命名・不変条件 |
| 設計の事前整理 | [design-refinement](.agents/skills/design-refinement/SKILL.md) | 非自明な feature / architecture の実装前 |
| 実装判断 | [engineering-decisions](.agents/skills/engineering-decisions/SKILL.md) | 方針決定・user へ返す判断の境界 |
| デバッグ | [diagnosing-bugs](.agents/skills/diagnosing-bugs/SKILL.md) / [debug-execution](.agents/skills/debug-execution/SKILL.md) | 再現 loop・実行経路の選択（AE 実機 GUI を含む） |
| review | [code-review](.agents/skills/code-review/SKILL.md) | diff のレビュー観点 |
| security | [security-maintenance](.agents/skills/security-maintenance/SKILL.md) / [security-audit](.agents/skills/security-audit/SKILL.md) | dependency 脆弱性・能動的探索 |
| 見積もり | [agent-delivery-estimation](.agents/skills/agent-delivery-estimation/SKILL.md) | release / milestone の capacity 判断 |
| docs 初期化・更新 | [onboarding](.agents/skills/onboarding/SKILL.md) | fresh contributor が辿れる docs の維持 |
| 文章 | [writing-discipline](.agents/skills/writing-discipline/SKILL.md) | README / ADR / Issue / PR / commit 等の残る文章 |
| 対話 | [interaction-discipline](.agents/skills/interaction-discipline/SKILL.md) | user とのやりとり・blocker の見せ方 |
| policy / Skill 整備 | [policy-evaluation](.agents/skills/policy-evaluation/SKILL.md) / [skill-selection](.agents/skills/skill-selection/SKILL.md) | Skill 導入・変更時 |
| worktree | [worktree-workflow](.agents/skills/worktree-workflow/SKILL.md) | worktree lifecycle と build cache 分離 |

導入実体と lock は `skills-lock.json` と `.agents/skills/` が正本。更新は `bunx skills update` で行い diff を PR で確認する。採否の記録は [docs/adr/ADR-0007.md](docs/adr/ADR-0007.md)。

## user へ判断を返す条件

[engineering-decisions](.agents/skills/engineering-decisions/SKILL.md) に従う。release merge の承認、外部契約・権利関係の未確認事項、破壊的操作は user 判断が必要。それ以外の自明な実装判断は agent が決める。

## 復旧の入口

会話履歴ではなく Issue / PR / branch / docs から再開する。[agent-recovery](.agents/skills/agent-recovery/SKILL.md) を参照。

## House rules

- source code（identifier・comment・log を含む）と commit message は英語。internal docs・Issue・PR・review discussion は日本語。
- commit message 形式: `<work-prefix>: <短い title>`
- JS/TS の package manager は Bun。text search は `rg`。新規 `.py` script は追加しない。container 定義は `Containerfile`。
- `.tmp/`（一時 artifact）と `.reference/`（外部参照 clone）は Git 管理外。実値の `.env` も commit しない（`*.example` のみ）。
- SDK 資産・秘密情報・個人環境の絶対パスを repo・Issue・PR・ログへ含めない。
