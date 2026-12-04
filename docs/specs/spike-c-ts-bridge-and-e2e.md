# Spec: Spike C — TS ブリッジと自動 E2E

Status: accepted (foundation)。Tracking Issue: [#3](https://github.com/ido-bata/aepic/issues/3)。
Target release: v0.1.0 (`release-0-1-0`)
出典: 元設計書 §8 Spike C。要求原文は [../design/aepic-design-v0.1.md](../design/aepic-design-v0.1.md)。

## 目的

`scripts/*.ts`（`types-for-adobe` 型付き ExtendScript）を `aepic-build` が型検査・ES3 変換・Rust スタブ生成し、`aepic test --e2e` が `ae-a8n` + `ae-devtools` で実 AE を無人検証する経路を完成させる。3 導線（CPUI 状態 / AEGP 直接 / TS 補完）が型安全に貫通することがゴール。

## User stories / acceptance

- US1: 開発者が `scripts/helpers.ts` に JSON シリアライズ可能な入出力を持つ関数を export すると、`build.rs` 経由で `tsc --noEmit`・ES3 トランスパイル・単一バンドル化・`src/generated/scripts.rs` の Rust 関数生成が自動実行される。
- US2: Rust から `generated::scripts::*` を呼ぶと `AEGP_ExecuteScript` 経由で実行され、返却 JSON が `Result<T, ScriptError>` として受け取れる。
- US3: `aepic test --unit`（L1: cargo test + tsc）と `aepic test --e2e`（L2: ae-a8n 実機）がそれぞれ実行でき、E2E は導線 A/B/C のスモークを自動アサーションする。
- US4: 失敗時にパニックメッセージ・AEGP エラーコード・スクリプト例外が構造化されて AI/開発者へ返る。

## Scope / non-scope

- In: `aepic-build`（TS パイプラインとスタブ生成）、`aepic-cli` の `test` コマンド、`ae-a8n`/`ae-devtools` 連携、テンプレートの `scripts/`・`tests/e2e/` 雛形。
- Out: AEGP で完結できる操作の TS 化（原則 AEGP 優先の判断基準はテンプレート AGENTS.md へ）、パフォーマンス計測基盤。

## 検証すべき仮説（未実証）

- `types-for-adobe` の型定義と ES3 ターゲット変換の互換性（JSON ポリフィル要否）。
- エクスポート関数シグネチャ解析 → Rust スタブ生成の実装方式。
- `AEGP_ExecuteScript` の戻り値・エラー伝播の実挙動。
- `ae-a8n` / `ae-devtools` でプラグインのパネル操作・プロジェクト状態アサーションがどこまで自動化できるか。

## 受入条件

- 導線 A/B/C が型安全に動作し、`aepic test` 1 本で L1・L2 が自動実行される（L2 は AE 環境前提）。
- テンプレートプロジェクトで上記が再現できる（テンプレート化 Issue と連携）。

## 依存

- Spike A（#1: プラグインロード・AEGP 経路）。Spike B（#2: 導線 A の CPUI UI が E2E 対象に含まれるため実質的に後続）。
