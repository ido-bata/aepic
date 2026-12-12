# Spec: テンプレート & CLI 完成

Status: accepted (foundation)。Tracking Issue: [#4](https://github.com/ido-bata/aepic/issues/4)。
Target release: v0.1.0 (`release-0-1-0`)
出典: 元設計書 §5・§8「PoC 完成」。要求原文は [../aepic-design-v0.1.md](../aepic-design-v0.1.md)。

## 目的

`aepic new` / `aepic build --install` / `aepic test` とプロジェクトテンプレートを切り出し、新規ディレクトリから 3 コマンドで初期プラグインの起動と E2E 成功を再現できる状態にする。

## User stories / acceptance

- US1: `aepic new <name>` が `aepic.toml`・`AGENTS.md`・`Cargo.toml`・`build.rs`・`src/`（lib/ui/actions/logic/generated）・`scripts/`・`tests/` を持つプロジェクトを生成し、セットアップ直後がビルド可能な初期状態になる。
- US2: `aepic build --install` が TS 検証・ES3 変換・スタブ生成・PiPL 生成・`cargo build`・`.bundle` 組立・ad-hoc 署名・開発用プラグインディレクトリ（user-level MediaCore）への実コピー install までを 1 コマンドで行う（AE 2027 は symlinked bundle を無視するためコピー必須。ADR-0009）。
- US3: `aepic test --unit` / `--e2e` が生成プロジェクトで動作し、導線 A/B/C のスモークが通る。
- US4: テンプレート同梱の `AGENTS.md` が、編集可/不可ファイル・AEGP 優先と TS 逃がしの判断基準・検証手順（`test --unit` → `build --install` → `test --e2e`）を明記し、会話履歴なしの AI/開発者が実装を開始できる。

## `aepic.toml` 最小スキーマ（元設計書 §5.2 を正本として採用）

```toml
[plugin]
name = "My Tool"
match_name = "AEPIC_MyTool"
identifier = "com.example.mytool"
version = "0.1.0"

[panel]
title = "My Tool"
menu = "Window"
default_size = [320, 480]

[scripts]
entry = "scripts/helpers.ts"
target = "es3"

[dev]
ae_plugins_dir = "auto"
```

## Scope / non-scope

- In: `aepic-cli` の `new`/`build`/`test` 完成、テンプレート一式、`.bundle` プラグイン仕様（Info.plist/PkgInfo/MacOS/Resources.rsrc）、署名・実コピー配置。
- Out: `aepic package`（署名・公証の本格化）、Windows 配置、ホットリロード、パブリッシュ用クレート公開の自動化。

## 依存

- Spike A/B/C の全て（hard dependency の連鎖（#1 → #2 → #3））。
