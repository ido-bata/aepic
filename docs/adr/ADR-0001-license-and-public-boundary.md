# ADR-0001: License と公開境界

- Status: accepted
- Date: 2026-12-04

## Context

`aepic` は public OSS として公開する。配布物にはフレームワーク本体・テンプレート・生成されるプラグインプロジェクトが含まれる。依存候補（Rust エコシステム、`objc2`、bindgen、CPUI 系、`types-for-adobe`）はいずれも permissive license（MIT / Apache-2.0 系）であり、`MIT OR Apache-2.0` のデュアルライセンスと互換である。一方、Adobe After Effects SDK は再配布を禁じるライセンスであり、ヘッダ・サンプル・生成済みバインディングを repo・テンプレート・crate・CI artifact に同梱できない。

## Decision

- aepic 自身は `MIT OR Apache-2.0` デュアルライセンスとする（`LICENSE-MIT` / `LICENSE-APACHE`）。
- Adobe SDK 資産と bindgen 生成物は一切コミットしない。SDK は利用者ローカルから `AESDK_ROOT` / `~/.config/aepic/config.toml` / 自動検出で解決する（[ADR-0003](ADR-0003.md)）。
- 公開境界を機械的に検査する `scripts/check/public-boundary.mts` を `validate:fast:repo` に組み込み、SDK 資産・生成物・秘密情報・個人絶対パスの混入を拒否する。

## Consequences

- 利用者は各自で SDK を入手する必要がある。これはライセンス上不可避であり、`aepic doctor` が導入手順を案内する。
- bindgen 生成物を配布できないため、`aepic-sys` は利用者環境での生成を前提とする。生成キャッシュはターゲット・SDK バージョンのハッシュ単位でローカルに持つ。
- 依存追加時はライセンス互換性を確認する（`security-maintenance` / `engineering-decisions` の tool 選定基準に従う）。
- 未確認の権利を前提にした公開はしない。新たな依存で license が判明しない場合は公開前に調査を Issue 化する。
