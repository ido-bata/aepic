# aepic API リファレンス

公開 safe API の一覧。生の AEGP suite・PiPL・FFI は `aepic-core` / `aepic-panel` / `aepic-sys` の内部に封じ込められ、plugin コードは原則この面だけを使う。能力の過不足は [ae-api-matrix.md](ae-api-matrix.md) を参照。

すべての AEGP 操作は `AeContext` を経由し、内部の dispatcher が AE メインスレッドへ直列化する。`AeContext` は `Clone + Send + Sync` で worker thread からも呼べる。戻り値は `aepic_core::Result<T>`（`AeError`）。

## パネルの表示期間をまたぐ要求（macOS、未公開）

CPUI の入力を受け付けた時点で `aepic_panel::display::PanelRequest::capture()` を呼ぶ。
表示中のネイティブパネルのフレーム外なら `None`。後から取り直した値で古い要求を承認しない。

```rust
use aepic_core::{AeContext, AeError, Result};
use aepic_panel::display::PanelRequest;

fn inspect_panel(ctx: &AeContext, name: String) -> Result<(bool, bool)> {
    let request = PanelRequest::capture()
        .ok_or_else(|| AeError::local("no active panel frame"))?;
    request.call(ctx, move |ae| ae.panel_visibility(&name))
}
```

`PanelRequest::call` は呼出元と `AeContext::call` の配送先の両方で `SameFrame` を要求する。
`status()` は呼び出したスレッドでの観測であり、別の場所での実行許可ではない。
元の描画中に AE がキューを再入処理しても、worker からの要求はキュー投入前に拒否する。
worker の結果を UI スレッドで同期的に待たない。受付後に表示世代が変われば配送先で拒否する。
対象の同一性は別条件であり、変更前に同じ同期処理内で再解決する。検査から書込みまでの
イベント処理、再入、分割した複数の配送を一括保護しない。パネルに依存しない Window
メニューの要求は従来の `ctx.call(...)` を使い、パネルが閉じていても拒否しない。

| 観測 | 判定 |
|---|---|
| AppKit の `viewDidHide`、`viewDidUnhide`、ウィンドウ移動開始、非表示フレーム、ビュー解放 | 古い世代は `Expired`。再描画・idle を待たず通知時点で失効 |
| 別ビュー、フレーム終了・再入、別スレッド、通知されない閉じ直しを含み得る後続フレーム | `Unknown`。同一の選択・表示値でも遅延書込みは非対応 |
| AE SDK の可視性照会のみ | 瞬時値。ドックの全遷移や非表示中の履歴を保証しない |
| プラグイン終了 | 既存 dispatcher が未配送と新規の要求を拒否。開始済み処理の取消しではない |
| macOS 以外 | ネイティブパネルとこの公開 API は未対応 |

世代には弱参照を使い、購読やタイマーを追加しない。既存ビューが保持されていても、
世代が生きていることだけでは実行できない。AppKit の通知が AE の各ドック操作に対応するか、
通知のない同一フレーム内の遷移、実機での配送順序は未確認。非同期結果は新しい操作で
再確認し、無条件に適用しない。

## エントリポイント（`aepic_panel::plugin!`）

```rust
aepic_panel::plugin! {
    app: ui::PanelApp,          // cpui::App 実装
    name_z: PLUGIN_NAME_Z,      // aepic.toml 由来の generated 定数
    match_name_z: PLUGIN_MATCH_NAME_Z,
    match_name: PLUGIN_MATCH_NAME,
    title: PANEL_TITLE,
    width: PANEL_DEFAULT_WIDTH,
    height: PANEL_DEFAULT_HEIGHT,
    commands: &[],              // Window メニュー追加コマンド
}
```

`PluginState`（`aepic_core::plugin`）が plugin 生存期間の状態を持ち、`state.context()` で `&AeContext`、`state.ae()` で script bridge 用の `&Ae`（main thread のみ）を返す。

## Panel UI の再描画

`cpui::App::ui` が受け取る `ui.waker()` は、任意スレッドから panel の再描画を要求する `cpui::Waker`（`Clone + Send + Sync`）を返す。worker thread で非同期処理（例: `actions::background_duplicate`）が完了したら `waker.wake()` を呼ぶと、AE メインスレッドで 1 フレームが走り `ui()` が再評価される。呼ばなければ status などの変更は次の入力イベントまで反映されない。UI の外（invoker など）では `cpui::Waker::new(|| {})` を渡せば no-op になる。

## `AeContext`（`aepic_core::context`）

| メソッド | 内容 |
| --- | --- |
| `projects()` / `project()` | 開いている project の列挙 / アクティブ project |
| `active_comp()` | アクティブ comp（viewer の comp） |
| `project_items(project)` | project item 列挙 |
| `layers(comp)` | comp の全レイヤー |
| `new_comp(project, name, w, h, duration_secs, fps)` | comp 作成 |
| `new_project(name)` | project 作成（script bridge 経由。`AEGP_NewProject` は名称指定不可のため） |
| `with_undo_group(name, f)` | 名前付き Undo group。ネスト可。`f` 内の全操作が 1 回の Undo step |
| `call(f)` | escape hatch: `&Ae`（生 suite）を main thread で受け取る低レベル境界。戻り値は `Send + 'static` |

## 寿命・停止契約（identity / shutdown）

**handle は identity token であり pointer ではない**: `Project` は project index + file path、`Item`/`Comp` は `AEGP_GetItemID` の安定 ID、`Layer` は comp + `AEGP_GetLayerID`（"never changes during the lifetime of the project"）を保持する。`AEGP_*H` の生 pointer は dispatch 内にしか存在せず、全メソッドが呼出毎に AE メインスレッド上で新鮮な handle を再解決する。これは SDK Guide "Data Types" の「callback をまたぐ handle キャッシュは推奨しない」という指針と一致する。

**削除は全経路で安全**: ID 再解決のため、safe API・AE UI・Undo・ExtendScript のどこで object が削除されても、以後の操作は解決失敗として clean な `AeError`（"no longer exists" 系）を返し、stale pointer が SDK に渡ることはない。Undo で復元された object は同じ ID を持つため、handle は正しく復活する。`Item::delete` / `Layer::delete` も同じ経路で失効する（明示的な invalidation は不要になった）。

**project identity**: AEGP に project ID は存在せず、`AEGP_ProjectH` は project 切替で slot 再利用される（実測）。保存済み project は file path を毎回照合する。未保存 project（path が空）は **untitled anchor** で補強する: 取得時に root folder の `AEGP_ItemH` pointer 値を記録し、毎回の解決で照合する（pointer 値の比較のみで dereference はしない）。item にも取得時 pointer の hint を持たせ、untitled project では ID + pointer の両方が一致した時だけ解決する。これにより「未保存 project を閉じて別の未保存 project を開く」際の item ID 衝突による誤再束縛を防ぐ（AE 2027 で実測・e2e 検証済み）。残余は malloc レベルの pointer 再利用の一致のみで、AEGP が提供する情報ではこれが限界。

**Dispatcher の停止**: plugin の death hook で `Dispatcher::shutdown` が走り、(1) 以後の `AeContext::call` は `AEGP dispatcher shut down` で即失敗、(2) queue に残った job は実行せず全 worker を error で解放、(3) enqueue+wake は shutdown と同一 mutex で順序付けられ、解放済み `Ae` への `AEGP_CauseIdleRoutinesToBeCalled` は起きない。plugin パネルや worker が death 後に `AeContext` clone を保持していても安全に失敗する。shutdown は `PluginState::drop` が field 解放より先に明示実行するため、`death_hook`/`StateGuard`/panic unwind の全経路で `Ae` suite 解放前に dispatcher が止まる。

**設計比較（SDK 正本で再検証済み）**:

- *ID 再解決（採用）* — `AEGP_GetLayerID`/`AEGP_GetLayerFromLayerID`（LayerSuite9）と `AEGP_GetItemID` + project 全域 flat 列挙（ItemSuite9、folder 内容を含む）で、item/layer/comp の逆引き再解決を実現。project は index + path 照合。pointer を一切 cache しないため SDK 推奨形に一致し、UI/Undo/ES 経由の削除にも安全。
- *短寿命借用*（dispatch 境界で handle 失効）— idle callback を跨いで `Project`/`Comp` を保持する通常 plugin パターンを拒否するため不採用。ID 保持は「pointer を保持しない」点で同等の安全性を持ちながら DX を維持する。
- *pointer キャッシュ + invalidation 木（旧案・棄却）* — AEGP に無効化通知がなく、UI/Undo/ES/project close の mutation を観測できないため、通常利用で stale pointer を渡しうる。元設計 §4.2 の危険領域隔離を満たさない。

## Project / Item（`aepic_core::model::project`）

- `Project`: `name`（item 列挙は `AeContext::project_items`、root folder は内部用）
- `Item`: `kind` / `name` / `set_name` / `select` / `is_selected` / `as_comp` / `duration_secs` / `dimensions` / `delete`
- `ItemKind`: `Comp` / `Folder` / `Footage` / `None` / `Other(i16)`

## Comp（`aepic_core::model::project::Comp`）

`name` / `dimensions` / `fps` / `duration_secs` / `num_layers` / `layer(index)` / `active_layer` / `create_null(name)` / `selected_layers` / `set_selected_layers(&[Layer])` / `set_dimensions` / `set_duration_secs`

レイヤー index は SDK と同じ **0-based・0 = 最前面（topmost）**。`Comp::layers` / `AeContext::layers` はこの順（top → bottom）で返す。範囲外 index は FFI 呼出前に `AeError` になる（AE は範囲外 index を plugin verification の modal dialog で報告するため、事前検査が安全性の一部）。

`selected_layers` は comp のタイムラインで現在選択されているレイヤーを返す（`AEGP_CollectionSuite2`）。`set_selected_layers` は選択を置き換える（`AEGP_NewCollection` + `AEGP_CollectionPushBack` + `AEGP_SetSelection`、CompSuite13）。別 comp の layer を渡すと mutation 前にエラーになる。

## Layer（`aepic_core::model::layer::Layer`）

`name` / `set_name` / `index` / `comp` / `flags` / `set_flag` / `shy` / `locked` / `in_point_secs` / `duration_secs` / `delete` / `duplicate` / `label` / `set_label`

`label`/`set_label` は `LabelId`（crate root から re-export）を介したラベルスロット操作。`LabelId` は検証済みの `0..=16`（`0` = no label、`1..=16` = AE のラベルカラー枠）で、`LabelId::new(raw)` / `LabelId::ALL` / `raw()` を提供する。`AEGP_LabelID` は `A_char`（i8）で、`AEGP_Label_NONE`(-1) は sentinel のため `LabelId` には含めない。`AEGP_SetLayerLabel` は UNDOABLE で、`with_undo_group` でバッチ化できる。AE のラベル名・色はユーザー設定の preference であり AEGP から読めないため、API は番号スロットのみを返す。

プロパティ操作は `Property` / `StreamValue` / `Keyframe` / `Interpolation`（`aepic_core::model::property`、crate root からも re-export）:

| メソッド | 内容 |
| --- | --- |
| `property_value(ctx, prop, time_secs)` | 値の読み取り（comp time） |
| `set_property(ctx, prop, value, time_secs, keyframe)` | 静的値の書き込み、または keyframe 挿入+値設定 |
| `set_keyframe(ctx, prop, value, time_secs)` | keyframe の挿入/更新 |
| `delete_keyframe(ctx, prop, time_secs)` | keyframe 削除 |
| `set_keyframe_interpolation(ctx, prop, time_secs, interp)` | Linear / Bezier / Hold |
| `property_keyframes(ctx, prop)` | keyframe 列挙（`Vec<Keyframe>`） |

`Property`: `AnchorPoint` / `Position` / `Scale` / `Rotation` / `Opacity` / `Audio` / `Marker`。
`StreamValue`: `Scalar(f64)` / `Vec2` / `Vec3` / `Color{r,g,b,a}`（stream type に応じた variant が必須。不一致は `AeError`）。

## 型付き TS ブリッジ（route C）

`scripts/*.ts` の `export function` は build 時に型検査・ES3 変換・Rust stub 生成され、`generated::scripts::<snake_case>(&ScriptContext, ...)` で呼ぶ。型写像: `string`/`number`（→ Rust `f64`。ExtendScript に整数/実数の区別はない）/`boolean`/`T|null`→`Option<T>`/`T[]`→`Vec<T>`/plain object→生成 serde struct（camelCase は `serde(rename)` で往復）/`Record<string,T>`/明示 `any`→`serde_json::Value`。union・tuple・function・非ローカル object 型は build エラー。

## CLI

`aepic doctor` / `aepic new <dir>` / `aepic build [--install|--release|--e2e]` / `aepic test [--unit|--e2e]`（bare `aepic test` = `--unit`）/ `aepic package` / `aepic --version`。
