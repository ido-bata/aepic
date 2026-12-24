# Contributing to aepic

aepic への貢献を検討してくれてありがとうございます。この文書は開発フローの入口です。プロジェクトの目的と現状は [README.md](README.md)、要求の正本は [docs/specs/](docs/specs/) と GitHub Issues にあります。

## 始め方

前提: [mise](https://mise.jdx.dev/) と git。toolchain は `mise.toml` で pin 済みです。

```sh
git clone https://github.com/ido-bata/aepic.git
cd aepic
mise install
bunx skills install --frozen-lockfile   # restores .agents/skills/ from the lock
mise run validate:fast
```

SDK に依存しない開発・テスト・静的検証はこの手順だけで完結します。After Effects SDK や AE 本体が必要な作業（ネイティブ境界の検証、実機 E2E）は各自のローカル環境で行います。SDK の入手と `aepic doctor` の読み方は [docs/development.md](docs/development.md) を参照してください。

## 開発フロー

1. GitHub Issue を選ぶ（受入条件・依存関係は Issue が正本）。
2. `release-0-3-0`（現在の release train）から Issue 番号のみの branch（例: `123`）を切る。依存がある場合は stacked PR として immediate predecessor を base にする。
3. 最初の meaningful commit を push し、PR を作成する。作業中は Draft、完了条件を満たしたら Ready for review。
4. `mise run validate:fast`（変更範囲に応じて `validate:integration`）を通し、[REVIEW.md](REVIEW.md) の基準で review したうえで merge commit で landing する。

詳細な delivery 規約は [AGENTS.md](AGENTS.md) と [docs/development.md](docs/development.md#github-delivery) に集約しています。release への統合・`main` への反映は [docs/release.md](docs/release.md) を参照してください。

## 言語・スタイル

- source code・commit message: 英語。commit は `<work-prefix>: <短い title>` 形式。
- Issue / PR / docs / review: 日本語。
- コード変更では [AGENTS.md](AGENTS.md) の Skill 表に従い、`system-quality` / `code-naming` / `quality-gate` を参照する。

## AI エージェントによる開発

このリポジトリは AI エージェントによる自律開発を前提に設計されています。`AGENTS.md` が dispatcher で、`.agents/skills/` に project-local の Agent Skills を導入しています（Git 管理外、`skills-lock.json` から `bunx skills install --frozen-lockfile` で復元）。Skills の更新は `bunx skills check` で差分を確認し、`bunx skills update` 後に diff を PR で review してください。採否の記録は [ADR-0007](docs/adr/ADR-0007.md) にあります。

## 行動規範

建設的で敬意ある参加をお願いします。問題や改善提案は Issue で歓迎します。
