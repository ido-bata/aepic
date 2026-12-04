# ADR-0003: AE SDK のローカル解決

- Status: accepted
- Date: 2026-12-04

## Context

Adobe SDK を repo に同梱できない（[ADR-0001](ADR-0001-license-and-public-boundary.md)）一方、`aepic-sys` の bindgen と全 SDK 依存ビルドはローカル SDK を必要とする。利用者・CI・AI エージェントが一貫した方法で SDK を発見できる必要がある。

## Decision

解決優先順位を固定する:

1. 環境変数 `AESDK_ROOT`
2. `~/.config/aepic/config.toml` の `[sdk] after_effects`（マシン単位・Git 管理外）
3. `~/Downloads/AfterEffectsSDK*` の自動検出

`aepic doctor` が各候補の実在性（`Headers/` の存在と必須ヘッダ）を検査し、未検出時は公式入手先と設定手順を案内する。bindgen 対象は実際に使う最小限のヘッダ・シンボルへ allowlist し、SDK バージョン差による破綻を局所化する。生成物は `target/` 配下にバージョンハッシュ単位でキャッシュし、コミットしない。

## Consequences

- SDK 非所持者は L1（`validate:fast` / `validate:integration` の SDK 非依存範囲）まで完結でき、L2/実機検証は SDK+AE 環境でのみ実行する。
- `~/.config/aepic/config.toml` は個人環境設定であり、repo・テンプレート・Issue に実パスを書かない。
- SDK バージョン差は `aepic doctor` の検査項目と allowlist で吸収し、未対応バージョンは明示的に fail させる。
