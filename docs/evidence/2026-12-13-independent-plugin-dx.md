# 独立プラグイン開発の実測記録（issue #34）

対象プラグイン: `LayerBatch`。開発は `.tmp/indep/layerbatch` のリポジトリ外独立プロジェクトで行い、受入後に `examples/layerbatch/` として本リポジトリへ収録した（後述「repo 収録時の差分」）。
選択レイヤーへの一括 rename / opacity 設定 / キーフレーム ramp / バックグラウンド複製を行う実用ツール。

## 開発手順の実測

| 手順 | 内容 | 備考 |
| --- | --- | --- |
| 1 | `aepic new layerbatch` | CLI 1 コマンド。`aepic.toml` / `Cargo.toml` / `build.rs` / `src/` / `scripts/` / `tests/` 生成 |
| 2 | `bun install` | tsc / esbuild / types-for-adobe |
| 3 | `Cargo.toml` の framework deps を branch `34` の head rev へ変更 | v0.2.0 未 tag のため。収録版は `dbd2096`（`_aepic` rename 含む）を pin。tag 発行後は `aepic new` が自動で正しい tag を書く |
| 4 | `src/actions.rs` / `src/ui.rs` / `scripts/ae.ts` を編集 | 後述 |
| 5 | `cargo build` → `aepic build --install` | bundle 生成・MediaCore へ install |
| 6 | `cargo test`（unit） | logic helper 2 件 PASS |

編集ファイルは `src/actions.rs`（約 100 行）、`src/ui.rs`（約 230 行）、`scripts/ae.ts`（追記 2 関数）、`src/logic.rs`（約 40 行）のみ。開発時点では `build.rs`・`lib.rs`・`src/generated/` は無編集（収録時の差分は後述）。

## SDK / unsafe への露出

- plugin コード内の `unsafe` は `PluginState::from_global_refcon` の 1 箇所のみ（E2E 境界、テンプレート由来）。AEGP suite・PiPL・メモリ管理の unsafe は全て framework 内に封じ込められている。
- `aepic-sys` / SDK ヘッダへの直接参照ゼロ。型は `Comp` / `Layer` / `Property` / `StreamValue` / `Keyframe` の safe API のみ。

## 診断・修正ループ

1. `tsc --noEmit` が `Record<string, boolean>` 注釈不足を検出 → 修正（typed TS bridge が型エラーを build 時に止めることを確認）。
2. `aepic_core::model::property` が private module で `Property`/`StreamValue` の import に失敗 → re-export パス `aepic_core::{Property, StreamValue}` に修正。**DX 上の gap**: エラーメッセージは private module を指すのみで正しい import パスを教えない → 本ブランチで `pub mod model` 化して解消済み（rustdoc / api-reference の例も同パスに統一）。
3. 上記を除き build/test は一発通過。AE 実機 E2E は環境要因（後述）で未検証。

## フレームワーク側で不足が判明し upstream 修正したもの

- **選択レイヤー列挙 API が存在しなかった**: `AEGP_GetNewCollectionFromCompSelection` + `AEGP_CollectionSuite2` を `Ae` に追加し `Comp::selected_layers` を公開（本ブランチの commit `645fc7c`）。これが無いと「選択レイヤーの一括操作」という代表シナリオが安全 API で書けなかった。
- ExtendScript 側の選択 API は `layer.selected` のみで AEGP には存在しない → route C（typed TS）で `selectLayersByName` を実装し route B と組み合わせた。これは SDK の実態であり framework の欠陥ではないが、API matrix への記載が必要。

## 実 AE 検証の状況

- bundle の build・install・単体テストは完了。
- 実 AE E2E（`aepic test --e2e`）は、検証中に発生した AE クラッシュ後の plugin scanner 障害（全 AEGP plugin が `No loaders recognized`）により未実施。再起動後に実施予定。
- 確認予定の項目: 選択一括 rename / opacity / ramp keyframe の実 AE 上の成果、Undo group の単一 step 化、background duplicate の UI 非ブロック、異常系（未選択時の 0 件処理）。

## repo 収録時の差分（`examples/layerbatch/`）

開発物をそのまま commit すると repo の lint gate（guard の clippy check が Git index を toolchain 無しで materialize して `cargo clippy` を実行する）を通らないため、以下を調整した。plugin 固有コード（`actions.rs` / `ui.rs` / `logic.rs` / `scripts/ae.ts`）は開発時と同一。

- `src/generated/` を snapshot として commit し、`build.rs` に「`node_modules` 非存在時は snapshot を再利用」する fallback を追加。`bun install` 済み環境では従来通り `aepic_build::plugin::emit` が pipeline を実行する。
- framework 側で TS bridge namespace を `__aepic` → `_aepic` に rename（commit `dbd2096`）。生成 bundle が commit されると snake_case identifier 規約に抵触するため。namespace は生成物内部の契約であり利用者 API ではない。
- `tests/smoke.mjs` に異常系（未選択時 `renamed=0`）と background duplicate の invoker（`duplicate_selected` / `duplicate_status`）を追加。harness invoker は framework template 側の e2e 専用コードであり plugin コードではない。

## bolt-cep 相当 DX との対応

- 手順数: new → install → build → test で 4 コマンド（template の想定通り）。
- 編集範囲: plugin 固有コード 3 ファイル + logic に限定され、framework 境界（`plugin!` macro・generated）に触れずに実用機能を実装できた。
- 残る gap: 選択 API が collection suite 経由である点の docs 化（api-reference / ae-api-matrix に記載済み）。re-export パスの discoverability は `pub mod model` 化で解消。
