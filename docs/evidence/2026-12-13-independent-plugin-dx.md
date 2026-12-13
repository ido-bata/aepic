# 独立プラグイン開発の実測記録（issue #34）

対象プラグイン: `LayerBatch`（`.tmp/indep/layerbatch`、リポジトリ外の独立プロジェクト）。
選択レイヤーへの一括 rename / opacity 設定 / キーフレーム ramp / バックグラウンド複製を行う実用ツール。

## 開発手順の実測

| 手順 | 内容 | 備考 |
| --- | --- | --- |
| 1 | `aepic new layerbatch` | CLI 1 コマンド。`aepic.toml` / `Cargo.toml` / `build.rs` / `src/` / `scripts/` / `tests/` 生成 |
| 2 | `bun install` | tsc / esbuild / types-for-adobe |
| 3 | `Cargo.toml` の framework deps を `rev = 645fc7c`（branch `34` head）へ変更 | v0.2.0 未 tag のため。tag 発行後は `aepic new` が自動で正しい tag を書く |
| 4 | `src/actions.rs` / `src/ui.rs` / `scripts/ae.ts` を編集 | 後述 |
| 5 | `cargo build` → `aepic build --install` | bundle 生成・MediaCore へ install |
| 6 | `cargo test`（unit） | logic helper 2 件 PASS |

編集ファイルは `src/actions.rs`（約 100 行）、`src/ui.rs`（約 230 行）、`scripts/ae.ts`（追記 2 関数）、`src/logic.rs`（約 40 行）のみ。`build.rs`・`lib.rs`・`src/generated/` は無編集。

## SDK / unsafe への露出

- plugin コード内の `unsafe` は `PluginState::from_global_refcon` の 1 箇所のみ（E2E 境界、テンプレート由来）。AEGP suite・PiPL・メモリ管理の unsafe は全て framework 内に封じ込められている。
- `aepic-sys` / SDK ヘッダへの直接参照ゼロ。型は `Comp` / `Layer` / `Property` / `StreamValue` / `Keyframe` の safe API のみ。

## 診断・修正ループ

1. `tsc --noEmit` が `Record<string, boolean>` 注釈不足を検出 → 修正（typed TS bridge が型エラーを build 時に止めることを確認）。
2. `aepic_core::model::property` が private module で `Property`/`StreamValue` の import に失敗 → re-export パス `aepic_core::{Property, StreamValue}` に修正。**DX 上の gap**: エラーメッセージは private module を指すのみで正しい import パスを教えない。docs / rustdoc の例を `aepic_core::Property` 形に揃える必要あり。
3. 上記を除き build/test は一発通過。AE 実機 E2E は環境要因（後述）で未検証。

## フレームワーク側で不足が判明し upstream 修正したもの

- **選択レイヤー列挙 API が存在しなかった**: `AEGP_GetNewCollectionFromCompSelection` + `AEGP_CollectionSuite2` を `Ae` に追加し `Comp::selected_layers` を公開（本ブランチの commit `645fc7c`）。これが無いと「選択レイヤーの一括操作」という代表シナリオが安全 API で書けなかった。
- ExtendScript 側の選択 API は `layer.selected` のみで AEGP には存在しない → route C（typed TS）で `selectLayersByName` を実装し route B と組み合わせた。これは SDK の実態であり framework の欠陥ではないが、API matrix への記載が必要。

## E2E smoke の構成（実 AE 検証待ち）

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

## 実 AE 検証の状況

- bundle の build・install・e2e feature build・単体テストは完了。
- 実 AE E2E（`aepic test --e2e`）は、検証中に発生した AE クラッシュ後の plugin scanner 障害（全 AEGP plugin が `No loaders recognized`）により未実施。**Mac の再起動待ち**。再起動後に `aepic test --e2e` で上記 smoke を実行する。
- 併せて #33 の crash fix（`Box<Ae>` による dispatcher 安定化、`Utf16Z` 修正、executor の `catch_unwind`）も同じ実行で検証される。

## bolt-cep 相当 DX との対応

- 手順数: new → install → build → test で 4 コマンド（template の想定通り）。
- 編集範囲: plugin 固有コード 3 ファイル + logic に限定され、framework 境界（`plugin!` macro・generated）に触れずに実用機能を実装できた。
- 残る gap: re-export パスの discoverability、選択 API が collection suite 経由である点の docs 化。
