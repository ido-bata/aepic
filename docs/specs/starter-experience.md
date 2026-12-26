# Spec: v0.3.0 Starter Experience — 生成物の構成と所有境界

Status: accepted。Tracking Issue: [#54](https://github.com/ido-bata/aepic/issues/54)（子: #55 App / #56 Components / #57 distribution）。
Target release: v0.3.0 (`release-0-3-0`)
出典: Issue #54 の Product contract。要求原文は [../aepic-design-v0.1.md](../aepic-design-v0.1.md)。

## 目的

`aepic new` の標準生成物を、動作確認用スモークから「初期化直後から使える小規模 AE ツール兼 UI リファレンス」へ引き上げる。bolt-cep のサンプル付き starter の考え方を、Rust/CPUI ネイティブパネルとして実現する。UI フレームワークは再発明せず、pin 済み CPUI の公開 widget を組み合わせる。

## 生成物の構成と所有境界

`aepic new <dir>` が生成するプロジェクトは、次の 3 領域に分かれる。境界は「利用者が編集してよいか」と「消しても残るべきか」で引く。

| 領域 | パス | 役割 | 消した場合 |
| --- | --- | --- | --- |
| App（実用画面） | `src/ui.rs` の `View::Labels`、`src/actions.rs`、`src/logic.rs` | レイヤーラベルツール本体。AE 選択状態の polling、ラベル適用（単一 undo group）、Routes（導線 A/B/C の実例） | 機能の中核。残す |
| Components（カタログ） | `src/catalog.rs`、`View::Components`、e2e の `catalog_*` rects | grid/media/widget の動作見本。サンプル機能であり framework ではない | `src/catalog.rs` 自体、`lib.rs` の `mod catalog;`、`ui.rs` の `use crate::catalog`・`catalog` フィールド・`View::Components` variant と `View::name` arm・`render_nav` メソッドとその呼出・match 分岐、`harness::publish` の `catalog` 引数・`catalog.rects` ループ・`catalog` JSON フィールド、`tests/smoke.mjs` の catalog block、`assets/` を消せば App はそのまま動く |
| Assets | `assets/` | カタログ用サンプル画像（base64 PNG）と差替え手順 | カタログと同時に不要になる |

- カタログの widget state は `CatalogState`（`src/catalog.rs`）に閉じ、App 側の state・AE 呼び出しと共有しない。
- e2e の `state` snapshot は `view` と `catalog` を常に publish するが、`catalog_*` の widget rects は Components view 表示中のみ fresh として出す（他 view では座標が stale になるため出さない）。
- 画像は `include_str!("../assets/sample.png.b64")` + `Bitmap::from_png` で binary に埋め込む。public-boundary check が source tree の binary file を禁じるため PNG は base64 テキストで配布する。runtime の CWD・checkout・外部 URL には依存しない。

## 受入条件（Issue #54 より）

- App/Components が通常配布 bundle に存在し、実 AE ドッキングパネルで利用できる。静止モックやテスト成功数だけを証明にしない。
- 狭い/広いパネルで成立し、実際のクリック・スクロール・リサイズ・画像表示を実機で確認する。
- label 操作・UI レイアウト・コンポーネント・asset packaging を統合し、#52 の関連 finding を解消または分離する。
- 公開予定クレートを隔離 registry に置き、無修正の `new`→依存導入→build/install→実機検証を再現する。公開 README・生成ガイドに実画面と使い方を示す。
- `release-0-3-0` を最終候補に freeze し、release gate と実機証跡を集約。main merge・crates.io 公開は承認まで留保。

## 非対象

Windows、完全 IME、公証、ホットリロード、全 CPUI/AEGP API の機械的実装、新規 UI フレームワーク。カタログのグリッドはパネル UI レイアウトであり、AE コンポ内レイヤー整列機能の要求ではない。

## 保存する v0.2.0 契約

AEGP 優先、安全 API、型付き TS 補完（ES3）、SDK 非同梱、crates.io 依存 pin、非干渉実機検証（`session_begin`/`session_end`）、配布物への test boundary 非混入（`check_release_boundary`）。

## 依存

- #55（Starter App: layer label tool）— landed via PR #58
- #56（Starter UI: components catalog）— landed via PR #60
- #52（v0.2.x findings）の関連項目 — 本 spec の範囲で処理
