# aepic API リファレンス

公開 safe API の一覧。生の AEGP suite・PiPL・FFI は `aepic-core` / `aepic-panel` / `aepic-sys` の内部に封じ込められ、plugin コードは原則この面だけを使う。能力の過不足は [ae-api-matrix.md](ae-api-matrix.md) を参照。

すべての AEGP 操作は `AeContext` を経由し、内部の dispatcher が AE メインスレッドへ直列化する。`AeContext` は `Clone + Send + Sync` で worker thread からも呼べる。戻り値は `aepic_core::Result<T>`（`AeError`）。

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
| `new_project(name)` | project 作成（script bridge 経由。AEGP に API なし） |
| `with_undo_group(name, f)` | 名前付き Undo group。ネスト可。`f` 内の全操作が 1 回の Undo step |
| `call(f)` | escape hatch: `&Ae`（生 suite）を main thread で受け取る低レベル境界。戻り値は `Send + 'static` |

## 寿命・停止契約（lifetime / shutdown）

**Dispatcher の停止**: plugin の death hook で `Dispatcher::shutdown` が走り、(1) 以後の `AeContext::call` は `AEGP dispatcher shut down` で即失敗、(2) queue に残った job は実行せず全 worker を error で解放、(3) enqueue+wake は shutdown と同一 mutex で順序付けられ、解放済み `Ae` への `AEGP_CauseIdleRoutinesToBeCalled` は起きない。plugin パネルや worker が death 後に `AeContext` clone を保持していても安全に失敗する。

**ハンドルの invalidation**: `Item`/`Comp`/`Layer` は各々 `HandleState`（有効性ノード）を持ち、親子関係が containment を反映する（Item → Comp → Layer）。safe API 経由の削除は伝播する:

- `Item::delete` → その item・派生 `Comp`（`as_comp`/`comp.item()` で取得）・配下 `Layer` が全 clone で無効化
- `Layer::delete` → その layer と全 clone が無効化（兄弟 layer は無効）
- 有効性ノードは raw handle pointer で process 内 global registry に intern されるため、同一 AE object を別経路・別 `AeContext` で再解決した handle（例: 2 回の `comp.layer(i)`）にも delete が伝播する。pointer が別 object に再利用された場合は新しい node が割り当てられる
- 無効化後の操作は SDK に stale handle を渡さず `AEGP handle is no longer valid` を返す
- shutdown は `PluginState::drop` が field 解放より先に明示実行するため、`death_hook`/`StateGuard`/panic unwind の全経路で `Ae` suite 解放前に dispatcher が止まる

**設計比較と境界（保証しない範囲）**: safe API が無効な SDK pointer を渡さないことを目標に、代替案を検討した:

- *永続 ID による再解決* — 不可。AEGP に ID→handle の逆引き API が存在しない（`AEGP_GetItemID` は取得のみ、`AEGP_RQM_ItemId` は render queue 専用）。Layer には安定 ID がなく index は mutation でずれる。
- *スコープ付き借用*（dispatch 境界で handle を失効）— plugin が idle callback を跨いで `Project`/`Comp` を保持する通常パターンを拒否するため不採用。
- *採用案* — containment invalidation 木 + pointer interning。safe API 経由の削除は必ず node を kill し、SDK 呼出前に `ensure_alive` が拒否する。

AEGP には無効化通知・validity query が存在しないため、**safe API を通らない mutation**（AE UI での削除・Undo・ExtendScript・project close）はどの設計でも観測不能であり、それらの後に保持した handle の利用は safe contract の外（`call(f)` escape hatch と同じ caller-beware 領域）とする。

## Project / Item（`aepic_core::model::project`）

- `Project`: `item(ctx)`
- `Item`: `kind` / `name` / `set_name` / `select` / `is_selected` / `as_comp` / `duration_secs` / `dimensions` / `delete`
- `ItemKind`: `Comp` / `Folder` / `Footage` / `None` / `Other(i16)`

## Comp（`aepic_core::model::project::Comp`）

`name` / `dimensions` / `fps` / `duration_secs` / `num_layers` / `layer(index)` / `active_layer` / `create_null(name)` / `selected_layers` / `set_dimensions` / `set_duration_secs`

`selected_layers` は comp のタイムラインで現在選択されているレイヤーを返す（`AEGP_CollectionSuite2`）。選択の**設定**は AEGP に API がなく、script bridge の `layer.selected` を使う。

## Layer（`aepic_core::model::layer::Layer`）

`name` / `set_name` / `index` / `comp` / `flags` / `set_flag` / `shy` / `locked` / `in_point_secs` / `duration_secs` / `delete` / `duplicate`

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

`scripts/*.ts` の `export function` は build 時に型検査・ES3 変換・Rust stub 生成され、`generated::scripts::<snake_case>(&ScriptContext, ...)` で呼ぶ。型写像: `string`/`number`/`boolean`/`T|null`→`Option<T>`/`T[]`→`Vec<T>`/plain object→生成 serde struct（camelCase は `serde(rename)` で往復）/`Record<string,T>`/明示 `any`→`serde_json::Value`。union・tuple・function・非ローカル object 型は build エラー。

## CLI

`aepic doctor` / `aepic new <dir>` / `aepic build [--install|--release|--e2e]` / `aepic test [--unit|--e2e]`（bare `aepic test` = `--unit`）/ `aepic package` / `aepic --version`。
