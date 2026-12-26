# Architecture

現時点の aepic は開発基盤段階であり、製品クレート（`aepic-sys` / `aepic-core` / `aepic-panel` / `aepic-build`）は未実装である。本書は確定した境界と、Spike で検証する仮説を分離して記述する。要求の原文は [aepic-design-v0.1.md](aepic-design-v0.1.md)、受入条件は [specs/](specs/)、判断の経緯は [adr/](adr/) を参照。

## クレート構成（目標）

元設計書の 5 クレート案を責務境界として採用する（[ADR-0002](adr/ADR-0002.md)）。公開 API 面を最小化し、SDK 依存と SDK 非依存を分離する。

| クレート | 責務 | 公開対象 |
| --- | --- | --- |
| `aepic-sys` | ローカル AE SDK `Headers/` からの bindgen FFI 生成・キャッシュ | `aepic-core` / `aepic-panel`（内部専用） |
| `aepic-core` | AEGP 安全ラッパー（RAII、Undo グループ、メインスレッドディスパッチャ、`catch_unwind`、TS 実行ブリッジ） | プラグイン開発者・AI |
| `aepic-panel` | `AEGP_PanelSuite` 連携、OS ウィンドウ埋め込み、CPUI 描画・入力仲介 | プラグイン開発者・AI |
| `aepic-build` | `build.rs` 用ビルドエンジン（`aepic.toml`、PiPL `.rsrc` 生成、TS 型検査・ES3 変換・Rust スタブ生成） | プラグインの `build.rs` |
| `aepic-cli` | `doctor` / `new` / `build --install` / `test`。SDK 診断・テンプレート展開・`.bundle` 組立・署名・配置・L1/L2 実行 | 開発者・CI・AI |

5 クレートはすべて workspace に存在し、`aepic-cli` が `new` / `build` / `test` / `package` / `doctor` を提供する。SDK 非依存の範囲（Rust ロジック、TS パイプライン、テンプレート展開）は CI とローカルで再現でき、SDK / AE 依存の経路はローカル環境と release candidate での実機検証に分離する（[ADR-0004](adr/ADR-0004.md)）。

## AE SDK の解決（非同梱）

Adobe SDK のヘッダ・サンプル・生成済みバインディングは Git・テンプレート・配布 crate・CI artifact のいずれにも含めない（[ADR-0001](adr/ADR-0001.md)、[ADR-0003](adr/ADR-0003.md)）。

解決優先順位（`aepic-cli` の `src/sdk.rs` が現行実装）:

1. 環境変数 `AESDK_ROOT`
2. `~/.config/aepic/config.toml` の `[sdk] after_effects`
3. `~/Downloads/AfterEffectsSDK*` の自動検出

`aepic doctor` は `Headers/` 配下の必須ヘッダ存在とツール有無を報告し、SDK 未検出時は導入手順を案内する。bindgen 生成物はターゲット・SDK バージョンのハッシュ単位でキャッシュする設計とし、生成物自体はコミットしない。

## 検証戦略（L1 / L2）

通常 ticket と release で検証の重さを分ける（[ADR-0004](adr/ADR-0004.md)、[quality/profile.json](../quality/profile.json)）。

| 層 | 内容 | 実行タイミング |
| --- | --- | --- |
| L1（`validate:fast`） | SDK 非依存の `cargo fmt` / `clippy` / `test`、repo 衛生検査（skills lock、公開境界スキャン） | 全 ticket の worker / integration gate |
| L1+（`validate:integration`） | L1 + SDK 非依存 crate の release build | ticket landing 前 |
| L2（実機 E2E） | `ae-a8n` + `ae-devtools` による実 AE 検証、SDK 依存ビルド | ネイティブ境界の成立に必要な箇所と release candidate freeze 後。通常 ticket に一律要求しない |

SDK / AE を持たない参加者でも L1 と repo 検査は完結する。未検証を PASS として記録しない。

## 公開境界

リポジトリに含めてよいもの / いけないもの:

- 含めない: Adobe SDK 資産、生成済み FFI バインディング、秘密情報、個人環境の絶対パス、非公開サービスへの依存。
- `scripts/check/public-boundary.mts` が tracked file を走査し、SDK 資産名・秘密情報パターン・個人絶対パスの混入を検査する（[ADR-0001](adr/ADR-0001.md)）。

## 未検証の技術仮説（Spike へ紐付け）

元設計書の提案のうち、上流正本または実機での検証が必要なもの。いずれも現時点で実証済みではない。

- `AEGP_PanelSuite` の実際の SDK 契約（Spike A、[specs/spike-a](specs/spike-a-sdk-resolution-and-minimal-panel.md)）
- 親 `NSView` の所有権・ライフサイクル、CPUI の埋め込み・描画・入力 API（Spike B、[specs/spike-b](specs/spike-b-cpui-embedding.md)）
- PiPL/署名/配置経路、AEGP のスレッド制約・メモリ解放（Spike A/C）
- TS の ES3 変換と型境界、`ae-a8n`/`ae-devtools` による実機検証範囲（Spike C、[specs/spike-c](specs/spike-c-ts-bridge-and-end-to-end.md)）
- 性能値・所要時間に関する全ての記述
