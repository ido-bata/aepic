# Development guide

## 対応環境

- host: macOS（Apple Silicon 優先）。WSL/Linux での SDK 非依存開発は原則可能だが、AE 実機検証は macOS が必要。
- toolchain: `mise.toml` で pin（Rust 1.90.0、Bun 1.4.5）。`rust-toolchain.toml` が Rust の native version source で、mise 側に競合する pin を増やさない。

## Bootstrap

```sh
mise install                          # pinned toolchain の導入
bunx skills install --frozen-lockfile # .agents/skills/ を skills-lock.json から復元
mise run validate:fast                # SDK 非依存の高速検証
```

`.agents/skills/` は Git 管理外である。`skills-lock.json` と `.gitignore` が committed state で、fresh clone は上の `bunx skills install` で同じ内容を復元する。lock の `computedHash` は `mise run validate:fast:repo` が検証する。

mise が使えない環境では、同等 version の Rust（`rust-toolchain.toml` 参照）と Bun を各自導入し、`cargo` / `bun` を直接使う。再現性の保証が落ちるため fallback は例外的な扱いとする。user-global の mise config が project lock にない tool を追加している場合、`mise install --locked` はその tool を「lockfile にない」と報告して失敗する。project の lockfile は変更せず、その tool を `mise install` で個別に導入する。

## SDK の導入（ネイティブビルドが必要な場合のみ）

1. Adobe から After Effects SDK をダウンロードする（利用者各自。再配布不可）。
2. 次のいずれかで場所を教える:
   - `export AESDK_ROOT=/path/to/AfterEffectsSDK_xxxx`
   - `~/.config/aepic/config.toml` に `[sdk]` `after_effects = "..."` を記述（このファイルはマシン単位・Git 管理外）
   - `~/Downloads/AfterEffectsSDK*` に展開（自動検出）
3. `aepic doctor`（現状は `cargo run -p aepic-cli -- doctor`）で診断する。

## 日常の検証

| 目的 | command |
| --- | --- |
| 高速な静的・単体検証（AE 不要） | `mise run validate:fast` |
| ticket landing 前 | `mise run validate:integration` |
| release candidate | `mise run validate:release`（freeze 後の対象 SHA で実行） |
| 環境診断 | `cargo run -p aepic-cli -- doctor` |

変更範囲に応じて最小十分な検証を選ぶ。通常 ticket にフルビルドや実機 E2E を一律要求しない（[ADR-0004](adr/ADR-0004.md)）。

## GitHub delivery

- Issue / PR / docs は日本語、code・commit は英語。
- 1 Issue = 1 ticket branch（branch 名は Issue 番号のみ）。base は原則 current release train（現在は `release-0-3-0`）、hard dependency があれば immediate predecessor branch への stacked PR。
- 最初の meaningful commit → push → PR 作成を一連の手順とする。active は Draft、readiness 達成で Ready。
- readiness と quality gate を満たした ticket PR は追加承認を待たず merge commit で landing する。landing 後に Issue を明示 close し、依存がなければ branch を削除する。
- `main` は release PR（現在は `release-0-3-0 -> main`）経由でのみ更新し、release merge には explicit user authorization が必要。
- review の基準は default branch の [REVIEW.md](../REVIEW.md) が正本。発見・修正・merge 判定を分離し、実装した agent 自身に承認させない。

規約の正本は `.agents/skills/github-delivery/SKILL.md`。

## worktree

複数 worker / 並行作業では worktree を使い、`mise run worktree:setup` / `mise run worktree:teardown` を frontend 非依存の入口とする（`worktree-workflow`）。worktree は物理 project root の `.tmp/worktrees/` にのみ作り、`target/` は worktree 間で共有しない。

Worktrunk を使う場合は、user config（`~/.config/worktrunk/config.toml`）の `[projects."github.com/ido-bata/aepic"]` に `worktree-path = "{{ repo_path }}/.tmp/worktrees/{{ branch | sanitize }}"` を設定する。project config（[.config/wt.toml](../.config/wt.toml)）は hook のみを持ち、root 外の worktree を作ろうとすると `worktree:setup` が失敗する。

## 一時 artifact と証跡の lifecycle

- `.tmp/runs/<attempt-id>/` — 検証 log・screenshot・調査用 clone（`references/<owner>/<repo>/`）。Git 管理外で、作業終了時に破棄する。
- review の evidence は PR / Issue / CI に残し、生成物を repo へ置かない。
- release candidate freeze 時は `git diff --name-status main...release-x-y-z` で差分を棚卸しし、一時検証 script や生データが混入していないか確認する。恒久保持する証跡だけを `docs/evidence/` に残し、保持理由と owner を明記する。
- 実値 `.env` は commit しない。schema は `*.example` のみ。

## Agent Skills

`.agents/skills/` が project-local の実体、`skills-lock.json` が採用版・commit・hash の正本。どちらも [ADR-0007](adr/ADR-0007.md) の採否記録に従う。

```sh
bunx skills check                     # 上流との差分を確認
bunx skills update                    # 内容 review 後に追従
bunx skills add <source> --skill <name> --gitignore   # 追加（--global は使わない）
bunx skills install --frozen-lockfile # lock から復元
```

導入済み Skill を直接編集しない。修正が必要な場合は正本の repository へ PR を出す。

## host guard

commit は host の `guard`（共通開発規約の pre-commit 検査）を通る。配置・命名の規則は `.config/guard/rules` ではなく上流の rule catalog が正本で、拒否は迂回せず同じ変更で直す。`guard check` は diff 基準を渡さないと一部の検査が NOT_RUN になるため、review では `guard check --base <target branch>` を使う。

配置契約に合わせた結果、ADR の file 名は `ADR-<number>.md`、template / example の入れ子 doc は `AGENTS.md.tpl`・`NOTES.md`・`PLUGIN-GUIDE.md` という名前にしている。理由と解除条件は [ADR-0010](adr/ADR-0010.md#6-host-guard-の配置命名契約へ配置を合わせた) にある。
