# aepic — root contract（dispatcher）

このファイルは短い入口である。詳細規則はここに複製せず、各Skill・Spec・ADR・Issueを正本として参照する。agent 環境の採否と経緯は [ADR-0007](docs/adr/ADR-0007.md) と [ADR-0010](docs/adr/ADR-0010.md) にある。

## プロジェクトの目的と境界

- `aepic` は、After Effects 向け AEGP＋ドッキングパネル型プラグインを bolt-cep 相当の DX で開発するための Rust フレームワーク兼テンプレート基盤（Public OSS、`ido-bata/aepic`）。
- 公開済みは v0.2.0（macOS Apple Silicon 優先の PoC）。開発中の release は v0.3.0。エフェクトプラグイン（PF）は対象外。要求の原文は [docs/aepic-design-v0.1.md](docs/aepic-design-v0.1.md)、受入条件は [docs/specs/](docs/specs/)。
- Adobe AE SDK のヘッダ・生成済み FFI バインディングはリポジトリ・テンプレート・配布物に**同梱しない**。各利用者のローカル SDK を `aepic doctor` / `AESDK_ROOT` / `~/.config/aepic/config.toml` で解決する。

## 正本の所在

- released source: `main`（最新 release は v0.2.0。tag と GitHub Release は不変参照）
- 現在の release 統合線: `release-0-3-0`（v0.3.0、Milestone `v0.3.0`、Draft release PR #59）
- durable な作業単位・受入条件・依存関係: GitHub Issues（native dependency が canonical）
- review / 検証 evidence: Pull Requests と CI。生データは `.tmp/runs/<attempt-id>/`
- 設計判断: [docs/adr/](docs/adr/)、要求: [docs/specs/](docs/specs/)、release 計画: [docs/release.md](docs/release.md)
- secret value の正本: 現時点で不在（配布・署名・deploy で secret が必要になった時点で SoT と採否を決めて記録する）

release planning に外部 control plane（Linear 等）は使わない（[ADR-0006](docs/adr/ADR-0006.md)）。

## 配置契約

成果物の位置は `.agents/skills/onboarding/SKILL.md` の §2（Mandatory artifact placement）が正本で、承認済み例外は無い。一時 artifact・agent worktree・調査用 clone は `.tmp/` 配下のみ（`.agents/skills/onboarding/references/temporary-artifacts.md`）。機械判定できる違反は `mise run validate:fast:repo`（skills lock 整合、公開境界スキャン）と host の `guard` が拒否する。

## Bootstrap / validation の入口

```sh
mise install                          # pinned toolchain (Rust + Bun)
bunx skills install --frozen-lockfile # .agents/skills/ を lock から復元（Git 管理外）
mise run validate:fast                # worker / ticket 向け高速 gate
mise run validate:integration         # landing 前 gate
mise run validate:release             # frozen candidate の release gate
cargo run -p aepic-cli -- doctor      # SDK / AE / tooling 診断
```

worktree は `.tmp/worktrees/` のみに作る。作成・削除は frontend 非依存の入口 `mise run worktree:setup` / `mise run worktree:teardown` を通す（`.agents/skills/worktree-workflow/SKILL.md`）。

## 作業の始め方（delivery）

- 1 top-level Issue = 1 durable ticket branch。branch 名は **Issue 番号のみ**（`<issue-number>`）。
- 最初の meaningful commit を直ちに remote へ publish し、head SHA 一致を確認してから PR を作る。active なら Draft、readiness 条件を満たせば Ready。
- independent ticket PR の base は target release branch（現在は `release-0-3-0`）。hard dependency がある場合は immediate predecessor branch を base にする stacked PR。
- readiness と quality gate を満たした ticket PR は追加の承認待ちをせず merge commit で landing する。landing 後に Issue を明示 close し、安全なら branch を削除する。
- `main` への統合は `release-0-3-0 -> main` の release PR のみ。**explicit user authorization が必須**で、他の merge / cleanup 指示から推定しない。
- review は default branch の [REVIEW.md](REVIEW.md) を基準にし、発見・修正・merge 判定を分離する（`.agents/skills/github-delivery/references/review-policy.md`）。

規約の詳細は `.agents/skills/github-delivery/SKILL.md` を参照する。

## 能力ごとの担当（Skill）

各担当の実体は `.agents/skills/<name>/SKILL.md`。`.agents/skills/` は Git 管理外で、`skills-lock.json` が採用版と hash の正本。更新は `bunx skills check` → 内容 review → `bunx skills update` の順で行う。

| 能力 | 担当 | 使う場面 |
| --- | --- | --- |
| delivery / Issue・PR・release | `github-delivery` | branch・PR・landing・release PR |
| 復旧 | `agent-recovery` | 中断・checkpoint からの再開 |
| 並行委譲 | `parallel-orchestration` / `sandbox-runtime` | 複数 worker への分解・委譲・隔離 |
| 作業単位 lifecycle | `worktree-workflow` | worktree の作成・掃除・build cache 分離 |
| 全体品質 | `system-quality` / `code-naming` | 要求保存・追加時の全体整合・責務と命名 |
| 不変条件 | `correctness-assurance` | 保証すべき不変条件と最小十分な検証手段 |
| 品質 gate | `quality-gate` | 検証 level・gate・CI の判断と実行 |
| 設計の事前整理 | `design-refinement` | 非自明な feature / architecture の実装前 |
| 実装判断 | `engineering-decisions` | 方針決定・user へ返す判断の境界 |
| バグ診断 | `diagnosing-bugs` | 再現できる失敗・性能劣化の原因特定 |
| 実行経路の選択 | `debug-execution` | デバッグ・動作確認の非干渉な実行経路 |
| 実行の非干渉 | `non-interference-execution` | 全 managed execution（下記） |
| review | `code-review` | diff を基準・仕様と照らす観点 |
| security | `security-maintenance` / `security-audit` | dependency 脆弱性・能動的探索 |
| 資源効率 | `resource-efficiency` | disk・CPU・時間の浪費を品質と再現性を保って削る |
| 見積もり | `agent-delivery-estimation` | release / milestone の capacity 判断 |
| docs 初期化・更新 | `onboarding` | fresh contributor が辿れる docs の維持 |
| 文章 | `writing-discipline` | README / ADR / Issue / PR / commit 等の残る文章 |
| 対話 | `interaction-discipline` | user とのやりとり・blocker の見せ方 |
| policy / Skill 整備 | `policy-evaluation` / `skill-selection` | Skill 導入・変更・policy 評価 |

## 実装時に経由する pointer

- コードの初回実装・追加・変更では、影響する既存の責務・階層・参照箇所を先に調べ、`system-quality` と `code-naming` に従って同じ変更で整合させる。今回生んだ不整合を先送りしない。
- 残る文章を書く前に `writing-discipline` を使う。
- 検証 level の選択は `quality-gate` と [quality/profile.json](quality/profile.json)、[ADR-0004](docs/adr/ADR-0004.md) に従う。通常 ticket に実機 E2E やフル release gate を一律要求しない。

## 実行の非干渉（全 managed execution）

`non-interference-execution` を、GUI デバッグの有無にかかわらず通常の shell / tool 呼び出し・子孫 process・hook・委譲・cleanup まで含む全実行経路に適用する。operator の対話環境（window 表示・focus・入力・clipboard・音声）へ干渉し得る経路は、事前に認定されたものだけを使い、認定がなければ fail closed にする。認定状態は環境側の evidence であり、規約の存在と混同しない。

## GUI を伴うデバッグ・動作確認

実行経路の選択は `debug-execution` に従う。

- **実機確認が必要でも、前面デバッグや未認定 GUI 経路への fallback は禁止。**
- 既定外の GUI 手段・実入力の操作は、その interaction ごとの個別明示承認が必要。承認がなければ **BLOCKED / NOT_RUN** として報告し、PASS 扱いしない。
- 起動を伴う検証は、起動前に hard timeout を確保してから実行する。必要な検証を省略・延期して成功と扱わない。
- 現時点で agent が使える認定済み GUI 経路は無い。AE 実機の視覚受入はヒトが実施し、agent は `.tmp/` の artifact・log で支援する（[ADR-0010](docs/adr/ADR-0010.md)）。

## top-level 委譲

現状の route 契約は同一 session 内の native subagent と profile 既定の範囲に限る。外部 provider / Herdr 等の runtime を使う委譲を導入する場合は、agent-routing 相当の route 契約と launcher を project-local に materialize してから使い、無断の provider fallback や native subagent への置換をしない。

## user へ判断を返す条件

`engineering-decisions` に従う。release merge の承認、外部契約・権利関係の未確認事項、破壊的操作、新しい外部依存や secret の導入は user 判断が必要。それ以外の自明な実装判断は agent が決める。

## 復旧の入口

会話履歴ではなく Issue / PR / branch / commit / `.tmp/runs/<attempt-id>/` から再開する。手順は `agent-recovery` を参照する。

## House rules

- source code（identifier・comment・developer 向け log を含む）と commit message は英語。internal docs・Issue・PR・review discussion は日本語。
- commit message 形式: `<work-prefix>: <短い title>`
- JS/TS の package manager は Bun。text search は `rg` / `rg --files`。
- 一時出力は物理 project root の `.tmp/` 配下に限定し、drive root・Desktop・home 直下・未認可領域へ書き込まない。既存 tool / CLI / task で足りる作業に単発 script を作らない。host の共通 pre-tool guard を通常操作に適用し、拒否を別 tool で迂回しない。
- 新しい script を `.py` で追加しない。project の言語（Rust / TypeScript / shell）を使う。
- container 定義は `Containerfile`。
- `.env` の実値は commit しない（`*.example` のみ）。SDK 資産・秘密情報・個人環境の絶対パスを repo・Issue・PR・ログへ含めない。
