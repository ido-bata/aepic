# 独立プラグイン開発の実測記録（issue #34）

対象プラグイン: `LayerBatch`。開発は `.tmp/indep/layerbatch` のリポジトリ外独立プロジェクトで行い、受入後に `examples/layerbatch/` として本リポジトリへ収録した（後述「repo 収録時の差分」）。
選択レイヤーへの一括 rename / opacity 設定 / キーフレーム ramp / バックグラウンド複製を行う実用ツール。

## 開発手順の実測

| 手順 | 内容 | 備考 |
| --- | --- | --- |
| 1 | `aepic new layerbatch` | CLI 1 コマンド。`aepic.toml` / `Cargo.toml` / `build.rs` / `src/` / `scripts/` / `tests/` 生成 |
| 2 | `bun install` | tsc / esbuild / types-for-adobe |
| 3 | `Cargo.toml` の framework deps を branch `34` の head rev へ変更 | v0.2.0 未 tag のため。収録版は `eade427`（analyzer 修正群を含む）を pin。tag 発行後は `aepic new` が自動で正しい tag を書く |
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
3. 上記を除き build/test は一発通過。実機 E2E で framework 側 bug 3 件を発見し修正（後述）。

## フレームワーク側で不足が判明し upstream 修正したもの

- **選択レイヤー列挙 API が存在しなかった**: `AEGP_GetNewCollectionFromCompSelection` + `AEGP_CollectionSuite2` を `Ae` に追加し `Comp::selected_layers` を公開（本ブランチの commit `645fc7c`）。これが無いと「選択レイヤーの一括操作」という代表シナリオが安全 API で書けなかった。
- ExtendScript 側の選択 API は `layer.selected` のみで AEGP には存在しない → route C（typed TS）で `selectLayersByName` を実装し route B と組み合わせた。これは SDK の実態であり framework の欠陥ではないが、API matrix への記載が必要。

## E2E smoke の構成

`tests/smoke.mjs` を plugin 固有に書き換え済み（e2e build も compile 確認済み）。
assertion は falsifiable に AE 側 DOM（`add_solid` / `layer_opacity` /
`layer_opacity_keyframes` / `comp_layer_names`）で観測し、plugin 側の
AEGP 呼び出し結果を独立 API surface で裏付ける:

- fixture: `new_comp` + solid 3 枚 → `comp_layer_names` で確認
- route B: `select_layers`（ExtendScript `layer.selected`）→ `rename_selected`
  / `set_opacity` → DOM で renamed/opacity を確認（未選択 layer は不変）
- route C: `ramp_times` の typed `number[]` 戻り値 → `add_opacity_ramp` で
  実 keyframe 挿入 → `layer_opacity_keyframes` で確認
- Undo: `key_os z cmd`（OS-level CGEvent）1 回で ramp 全体が revert される
  ことを keyframe 数の減少で確認
- 異常系: 全選択解除後の bulk op が `renamed=0` でエラーにならないこと
- バックグラウンド処理: `duplicate_selected`（worker thread 起動、即時 return）
  → `duplicate_status` poll で完了を確認し、comp の layer 数増加を DOM で裏付け
- `session_begin`/`session_end` でユーザーの project を保護

## 実 AE 検証の結果（AE 2027, macOS — 全項目 PASS）

`aepic test --e2e` を実 AE 2027 で実行し、上記 smoke が **全項目 PASS** した。route B（AEGP rename/opacity/duplicate）、route C（typed TS `ramp_times`/`layer_opacity`/`layer_opacity_keyframes`）、OS-level undo（`key_os z cmd`）、background thread duplicate、session lifecycle を実機で確認。template 由来 project と **2 plugin 同時 resident** の状態でも全項目 PASS し、plugin 間の protocol 分離（plugin 別 trigger file）も実証された。

実機検証で発見・修正した framework bug（いずれも本 stack に収録）:

- `Layer::name` が rename 未実施 layer で空文字を返した → SDK 仕様の `utf_source_name` fallback を実装（rename/opacity/keyframe 系 assert が全てこれに起因して失敗していた）
- `aepic test` の AE process 検出が version を区別せず AE 2026/2027 を取り違える → resolved app path で scope
- e2e feature が `AEGP_RegisterIdleHook` を二重登録 → AE plugin verification の modal dialog が main runloop を凍結（「startup dialog?」の正体）。`PanelSpec::on_idle` で単一 dispatch idle hook に集約
- smoke script の `Buffer.toString('utf8')` typo、`layers_by_name` の期待順（comp stack 順）を修正

## 追補: review 再指摘への対応（route A 実 UI 駆動 + 生成物鮮度）

release-0-2-0 の再レビューで「正常系テストの成功だけでは実用性の証明にならない」「生成物の鮮度保証が無い」と指摘され、以下を追加した（branch `34`）。

- **route A の実 UI 駆動**: 従来の smoke は invoker/state 経由の検証が中心だったため、`state` protocol が公開する widget `rects` を使い、prefix input への click + 1 文字ずつの `key` 入力、rename/opacity/ramp/duplicate 各 button の実 click を追加。typing→rename→opacity→ramp→background duplicate を status text と DOM invoker の両面で検証し、実 AE 2027 で全項目 PASS。この過程で **`ui.waker()` が no-op で worker 完了後に panel が再描画されない framework 欠陥**を検出し、`CpuiHost` の `Context::set_waker` + `PanelBackend::set_wake_sink` + `performSelectorOnMainThread` の main-thread frame 経路を実装（`docs/api-reference.md` / template `AGENTS.md` に契約を記載）。
- **生成物の鮮度**: `emit` が `src/generated/fingerprint.txt`（`aepic.toml` + scripts entry 配下の FNV-1a fingerprint）を出力し、toolchain 非搭載時の snapshot 再利用は `plugin::inputs_fingerprint` 照合で stale を panic させる。fresh/stale/toolchain 有の 3 経路を実測し、fingerprint の determinism・入力範囲を unit test で固定。

## repo 収録時の差分（`examples/layerbatch/`）

開発物をそのまま commit すると repo の lint gate（guard の clippy check が Git index を toolchain 無しで materialize して `cargo clippy` を実行する）を通らないため、以下を調整した。plugin 固有コード（`actions.rs` / `ui.rs` / `logic.rs` / `scripts/ae.ts`）は開発時と同一（`ui.waker()` 対応の `background_duplicate` 引数追加を除く — 追補参照）。

- `src/generated/` を snapshot として commit し、`build.rs` に「`node_modules` 非存在時は snapshot を再利用」する fallback を追加（`src/generated/fingerprint.txt` との照合で stale snapshot は panic）。`bun install` 済み環境では従来通り `aepic_build::plugin::emit` が pipeline を実行する。
- framework 側で TS bridge namespace を `__aepic` → `_aepic` に rename（commit `dbd2096`）。生成 bundle が commit されると snake_case identifier 規約に抵触するため。namespace は生成物内部の契約であり利用者 API ではない。
- 収録後の framework 修正（analyzer の param 名 bug 修正・`export var` 対応・tsconfig 読み込み）を取り込むため rev を更新して `src/generated/` を再生成。stub の引数名が `arg0..` ではなく `name`/`width`/`height`/`duration`/`count`/`step` の実名になり、typed bridge の可読性が向上したことを生成物で確認した。その後の実 AE 検証で見つかった `Layer::name` fallback・idle hook 二重登録・AE process scope・`ui.waker()` wake plumbing の修正を取り込むため `5dcacb4` へ更新。
- `tests/smoke.mjs` に異常系（未選択時 `renamed=0`）と background duplicate の invoker（`duplicate_selected` / `duplicate_status`）を追加。harness invoker は framework template 側の e2e 専用コードであり plugin コードではない。

## bolt-cep 相当 DX との対応

- 手順数: new → install → build → test で 4 コマンド（template の想定通り）。
- 編集範囲: plugin 固有コード 3 ファイル + logic に限定され、framework 境界（`plugin!` macro・generated）に触れずに実用機能を実装できた。
- 残る gap: 選択 API が collection suite 経由である点の docs 化（api-reference / ae-api-matrix に記載済み）。re-export パスの discoverability は `pub mod model` 化で解消。
