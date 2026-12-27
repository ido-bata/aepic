# AEGP 能力表（safe API coverage matrix）

`aepic-core` が取得する AEGP suite と、安全 API（`AeContext` + 型付き
ハンドル）でのカバー状況の正本。Issue #32 の受入条件に対応する。

凡例: ✅ 安全 API で利用可能 / ◐ 一部のみ / ❌ 未対応（低レベル境界または
script bridge で代替）

## Suite 取得状況

`Ae::new` が `AcquireSuite` で取得し、`Drop` で `ReleaseSuite` により解放
する。バージョンは SDK ヘッダの最新に合わせる。

| Suite | version | 用途 |
| --- | --- | --- |
| AEGP_RegisterSuite5 | 5 | plugin 登録・idle hook |
| AEGP_CommandSuite1 | 1 | Window メニューコマンド |
| AEGP_PanelSuite1 | 1 | ドッキングパネル |
| AEGP_ItemSuite9 | 9 | project item 列挙・選択・名前・`AEGP_GetItemID`・`AEGP_GetActiveItem` |
| AEGP_CompSuite13 | 13 | comp 作成・次元・レイヤー列挙・`AEGP_SetSelection`・`AEGP_GetMostRecentlyUsedComp` |
| AEGP_UtilitySuite6 | 6 | undo group・idle 起こし・script 実行 |
| AEGP_MemorySuite1 | 1 | AE メモリハンドル確保/解放（内部用） |
| AEGP_ProjSuite6 | 6 | project 列挙・root folder・path・`AEGP_NewProject`（aepic 未使用: 名称指定不可） |
| AEGP_LayerSuite9 | 9 | レイヤー名・flag・時刻・プロパティ・`AEGP_GetLayerID`/`GetLayerFromLayerID`（handle 再解決）・`AEGP_GetLayerLabel`/`AEGP_SetLayerLabel` |
| AEGP_StreamSuite7 | 7 | ストリームの ID、値の取得と設定、式の有無 |
| AEGP_KeyframeSuite5 | 5 | キーフレーム列挙・挿入・削除・補間・片側の時間イーズ |
| AEGP_CollectionSuite2 | 2 | タイムラインの選択項目の列挙とレイヤーの選択 |

選択レイヤーの一覧には `selected_layers` を使う。プロパティと選択キーも区別する場合は `timeline_selection` を使う。未対応の項目は残り、選択を読み取れないときはエラーになる。

## ドメイン別カバー状況

| 領域 | 状況 | 安全 API |
| --- | --- | --- |
| project 列挙・選択 | ✅ | `AeContext::projects` / `project`、`Item::select` / `is_selected` |
| 編集対象 | ◐ | `AeContext::editing_target` はアクティブ項目と最終使用コンポの一致、最終使用のみ、該当なし、判別不能を区別する。実行直前は同じコールバックでプロジェクトとコンポを再照合する。前面ビューアとフォーカスは保証しない。`active_comp` は最終使用のみ |
| 選択の変化 | ◐ | `subscribe_selection` は購読中のみ idle ごとに 1 回、選択項目を読み、選択レイヤーだけを ID 順に並べる。最新の変化だけを配送する。レイヤー以外は有無のみ。`LayerSelection::is_current` は再照合のみ、`with_current` は一致した場合だけ同じ呼び出し内で操作する |
| project item | ✅ | `Item::kind` / `name` / `set_name` / `as_comp` / `duration_secs` / `dimensions` / `delete` |
| comp | ✅ | `AeContext::active_comp` / `new_comp`、`Comp::name` / `dimensions` / `fps` / `duration_secs` / `num_layers` / `layer` / `active_layer` / `set_selected_layers` / `set_dimensions` / `set_duration_secs` |
| comp 作成 | ✅ | `AeContext::new_comp`（root folder へ `AEGP_CreateComp`） |
| null layer 作成 | ✅ | `Comp::create_null` |
| レイヤー | ✅ | `Layer::name` / `set_name` / `index` / `comp` / `flags` / `set_flag` / `shy` / `locked` / `in_point_secs` / `duration_secs` / `delete` / `duplicate` |
| 選択レイヤー | ✅ | `Comp::selected_layers`（読み取り）/ `Comp::set_selected_layers`（`AEGP_NewCollection` + `AEGP_CollectionPushBack` + `AEGP_SetSelection` で置き換え。別 comp の layer は mutation 前に拒否） |
| プロパティ値 | ◐ | `Layer::property_value` / `set_property`（AnchorPoint/Position/Scale/Rotation/Opacity/Audio/Marker の主要 stream のみ） |
| キーフレーム | ◐ | `set_keyframe` / `delete_keyframe` / `set_keyframe_interpolation` / `property_keyframes`、`Comp::timeline_selection` / `Layer::temporal_key` / `TemporalKey::set_ease`。不透明度と回転の一次元キーに対応。コンポ、ストリーム ID とキーを再照合し、既存ベジェの片側のみ変更可。空間補間とロービングは未対応 |
| Undo | ✅ | `AeContext::with_undo_group`（名前付き undo group、ネスト対応） |
| スレッド越境 | ✅ | `AeContext`（`Send + Sync`）。worker thread からの呼び出しは idle hook 経由で main thread に直列化。panic は `AeError` に変換 |
| project 新規作成 | ◐ | `AeContext::new_project`（`AEGP_NewProject` は存在するが名称指定不可・現行 project を保存せず閉じるため、名称を取る `app.newProject` script bridge を使用） |
| project close | ❌ | AEGP suite に close API なし（SDK 制約）。script bridge（`app.project.close()`）で代替 |
| handle 寿命 | ◐ | `Project`、`Comp`、`Layer` を同じセッション内で比較できる。`Layer::id` は改名や並べ替えで変わらない。削除は再解決時に検出する。パス、ルートフォルダー、保存済みの項目の比較値を含むすべての識別情報が再利用されると、プロジェクトの切り替えを識別できない（api-reference の寿命・停止契約を参照） |
| marker / text / effect / mask | ❌ | 型付きラッパ未整備。`AeContext::call` の低レベル境界から suite を直接呼ぶか script bridge を使う |
| footage import / render / queue | ❌ | 対象外（v0.1.0 スコープ） |

## 低レベル拡張境界の契約

- `AeContext::call` — main thread 上で `&Ae`（生 suite テーブル）を受け取る
  escape hatch。戻り値は `Send + 'static` 必須。通常の機能実装では使わず、
  型付き API が未対応の suite 呼び出しに限定する。
- `PluginState::ae()` — AE main thread（panel event handler 等）でのみ有効な
  `&Ae` 参照。script bridge（`ScriptContext`）と低レベル呼び出し用。
  `&Ae` は `!Send`/`!Sync` で、worker thread へ持ち出せない（compile-time
  に拒否される）。
- `aepic-sys` — FFI binding 層。利用者 crate が直接依存することは
  テンプレートの依存関係に含まれるが、機能コードでの直接利用は
  上記境界の内側に限定する運用とする。

## 未対応と SDK 制約の区別

- **SDK 制約**（aepic では解決不能）: project の close は AEGP suite に
  存在しない（`AEGP_NewProject`/`AEGP_OpenProjectFromPath` はあるが close
  はない）。render/encode は AEGP の責務外。
- **aepic 未対応**（今後の拡張余地）: marker/text/effect/mask の型付き
  wrapper、空間/時間補間の分離、project 新規作成の名称付き native 化
  （`AEGP_NewProject` は名称を取れない）、collection の他 item 種別。
  必要になった能力から順に追加する。
