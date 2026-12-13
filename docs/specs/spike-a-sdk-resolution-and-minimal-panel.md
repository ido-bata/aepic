# Spec: Spike A — SDK 解決と最小パネル

Status: accepted (foundation)。Tracking Issue: [#1](https://github.com/ido-bata/aepic/issues/1)。
Target release: v0.1.0 (`release-0-1-0`)
出典: 元設計書 §8 Spike A。要求原文は [../aepic-design-v0.1.md](../aepic-design-v0.1.md)。

## 目的

ローカル AE SDK を解決し、`AEGP_PanelSuite` で macOS にドッキング可能な最小パネルを生成し、AEGP 経由でアクティブコンポへヌルレイヤーを 1 つ作成できることを実機で証明する。CPUI・TS ブリッジは対象外。

## User stories / acceptance

- US1: AE SDK を持つ macOS 環境で、`AESDK_ROOT` / `~/.config/aepic/config.toml` / 自動検出のいずれかから SDK を解決し、bindgen で FFI を生成してビルドできる。
- US2: 生成した `.bundle` が After Effects にロードされ、Window メニューからドッキング可能なパネルが開く。
- US3: パネル内の操作（初期はボタン等の最小 UI でよい）で、Undo グループ付きの AEGP 呼び出しによりアクティブコンポへヌルレイヤーが 1 つ作成される。
- US4: SDK 非依存の L1 検証（cargo test / fmt / clippy）は SDK なし環境でも通る。SDK 必須の検証は実機で行い、未実施を PASS にしない。

## Scope / non-scope

- In: `aepic-sys`（bindgen・キャッシュ）、`aepic-core` の最小安全ラッパー（catch_unwind・RAII・Undo グループ）、`aepic-panel` の最小パネル登録、PiPL `.rsrc` 純 Rust 生成、`.bundle` 組立・ad-hoc 署名・user-level MediaCore への実コピー install の最小経路。
- Out: CPUI 描画（Spike B）、TS ブリッジ（Spike C）、`aepic new` / テンプレート完成形、Windows、IME、日本語 UI。

## 検証すべき仮説（未実証）

- `AEGP_PanelSuite` の実際の SDK 契約（登録フック・`AEGP_PlatformViewRef` の型と所有権）。
- PiPL リソースを純 Rust で生成した `.rsrc` が macOS で受理されるか。
- ad-hoc 署名 + user-level `~/Library/Application Support/Adobe/Common/Plug-ins/7.0/MediaCore/` への実ディレクトリ配置でのロード可否（symlink は AE が無視する）。
- AEGP のメインスレッド制約・`AEGP_MemHandle` 解放の実挙動。

## 受入条件（Definition of Done）

- 手元 macOS の AE で `.bundle` がロードされ、ドッキング可能な単色パネルが表示される。
- クリック操作でアクティブコンポにヌルレイヤーが 1 つ生成される（実機エビデンス: 操作前後のプロジェクト状態またはログ）。
- `aepic doctor` が SDK 解決結果を正しく報告する。
- L1 検証が green。実機検証の手順・結果・環境（AE バージョン・macOS・arch）が Issue/PR に記録される。

## 実機検証結果（2026-12-12、PR #13 / Issue #1、ADR-0009）

AE 2027 (27.0.0) / macOS 27.2.1 / arm64 で全受入条件を確認済み。検証により以下が確定した。

- AEGP プラグインの実フォーマットは `.bundle`（`MH_BUNDLE`）であり、`.plugin` 接尾辞はローダに拒否される。
- PiPL `.rsrc` に加え、`PluginDataEntryFunction3` / `AEGPEntryPointFunc` の export が AE 2027 の発見経路として必要。
- install は symlink 不可。user-level `~/Library/Application Support/Adobe/Common/Plug-ins/7.0/MediaCore/` への実ディレクトリコピーが必要。
- `AEGP_RegisterCommandHook` は Window メニューコマンド毎に個別登録が必要。

## 依存

- なし（最初の Spike）。ただし `aepic-cli` の `doctor` 拡張を含む。
