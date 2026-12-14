# Development guide

## 対応環境

- host: macOS（Apple Silicon 優先）。WSL/Linux での SDK 非依存開発は原則可能だが、AE 実機検証は macOS が必要。
- toolchain: `mise.toml` で pin（Rust 1.90.0、Bun 1.4.5）。

## Bootstrap

```sh
mise install            # pinned toolchain の導入
mise run validate:fast  # SDK 非依存の高速検証
```

mise が使えない環境では、同等 version の Rust（`rust-toolchain.toml` 参照）と Bun を各自導入し、`cargo` / `bun` を直接使う。再現性の保証が落ちるため fallback は例外的な扱いとする。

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
- ticket PR は merge commit のみで landing。landing 後に Issue を明示 close し、依存がなければ branch を削除する。
- `main` は release PR（現在は `release-0-3-0 -> main`）経由でのみ更新し、release merge には explicit user authorization が必要。

規約の正本は [.agents/skills/github-delivery/SKILL.md](../.agents/skills/github-delivery/SKILL.md)。

## worktree

複数 worker / 並行作業では worktree を使い、`mise run worktree:setup` / `mise run worktree:teardown` を frontend 非依存の入口とする（[worktree-workflow](../.agents/skills/worktree-workflow/SKILL.md)）。`target/` は worktree 間で共有しない。

## 一時 artifact

- `.tmp/` — 検証結果・log・screenshot 等の一時物（Git ignore）
- `.reference/` — 外部 repo の参照 clone（Git ignore、build/test/run の必須条件にしない）
- 実値 `.env` は commit しない。schema は `*.example` のみ。

## Agent Skills

`.agents/skills/` が project-local 正本、`skills-lock.json` が導入記録。更新は `bunx skills update` → diff を PR で review。採否は [docs/adr/ADR-0007.md](adr/ADR-0007.md)。
