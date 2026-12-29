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
| `active_comp()` | 最後に使ったコンポ。見つからないときはエラー |
| `editing_target()` | アクティブな項目と最終使用コンポを照合し、選択を取得する |
| `subscribe_selection()` | 編集対象の変化を購読する |
| `project_items(project)` | project item 列挙 |
| `layers(comp)` | comp の全レイヤー |
| `new_comp(project, name, w, h, duration_secs, fps)` | comp 作成 |
| `new_project(name)` | project 作成（script bridge 経由。`AEGP_NewProject` は名称指定不可のため） |
| `with_undo_group(name, f)` | 名前付き Undo group。ネスト可。`f` 内の全操作が 1 回の Undo step |
| `call(f)` | escape hatch: `&Ae`（生 suite）を main thread で受け取る低レベル境界。戻り値は `Send + 'static` |

## 編集対象と選択の変化

`editing_target()` は AE のメインスレッドで 1 回の呼び出し中に読み取る。ビューアを前面に出したり、項目やレイヤーの選択を変えたりしない。`EditingTarget` は次の 4 通りで、SDK 呼び出しの失敗は `Err(AeError)` で返す。

| 戻り値 | 判断できたこと |
| --- | --- |
| `Active(selection)` | アクティブな項目がコンポで、最終使用コンポとも一致した。明示的に選択されたレイヤーを取得できた。選択が空のこともある |
| `Recent(comp)` | アクティブなコンポ項目がなく、最終使用コンポだけが分かった |
| `None` | 開いたプロジェクトがない、またはアクティブなコンポ項目も最終使用コンポもない |
| `Unknown` | 両者の不一致、コンポ項目だけがアクティブ、選択コレクションが取得不能、複数プロジェクトなど |

`Active` でも、前面のビューアやキーボードのフォーカスまでは特定できない。`LayerSelection::comp()` と `Comp::project()` から所属を確認できる。`layers()` は重複を除いた ID 順のレイヤーで、改名や並べ替えでは同一性が変わらない。`contains_other_items()` はレイヤー以外の選択の有無だけを示す。例えば選択したプロパティの入れ替わりを判定する用途には使えない。

### 購読と実行直前の照合

`subscribe_selection()` の返す `SelectionSubscription` は、次の idle で初期状態を受け取る。その後は前回受け取った状態と異なる最新の 1 件だけを保持する。読み取れなかったときは `Unknown` に切り替わる。`try_recv()` は未着や変化がないときに `Ok(None)` を返し、AE にはアクセスしない。ワーカーでは `recv()` で変化を待ってからパネルの再描画を要求できる。メインスレッドでの待機はエラーになる。

パネルを隠すときは購読を破棄するか `unsubscribe()` を呼ぶ。解除時とプラグイン終了時には未読の状態も破棄し、待機中の呼び出しはエラーで戻る。解除後の読み取りや、古い読み取りの遅延結果は配送しない。

購読中は既存の idle hook がキュー処理後に全購読者で 1 回だけ取得する。購読者がいなければこの取得は行わない。1 回の取得で選択コレクションの各項目を調べ、選択レイヤー数を L として ID 順に O(L log L) で並べる。コンポ内の全レイヤーは走査しない。通常の `Layer` 操作では引き続き項目の再解決にプロジェクトの列挙が必要になる。

idle の合間の一時的な変化は観測できない。`LayerSelection::is_current(ctx)` は呼び出した時点での一致を返す。ワーカーからの確認と実行を分けると、その間に選択が変わり得る。`with_current` なら、表示した選択と実行直前の選択が一致した場合だけ、同じメインスレッド呼び出し内で操作を行う。次の例では対象が変わったときに `Ok(None)` を返す。

```rust
use aepic_core::{AeContext, LayerSelection, Result};

fn current_names(ctx: &AeContext, shown: &LayerSelection) -> Result<Option<Vec<String>>> {
    shown.with_current(ctx, |main, current| {
        current.layers().iter().map(|layer| layer.name(main)).collect()
    })
}
```

実行してよい条件は呼び出し側が決める。照合はその時点の比較であり、後続の操作全体の成功や取り消しを保証しない。

例えば「字幕」という同名のレイヤーを同じ位置に作り直しても、レイヤー ID が変われば以前の要求は実行されない。最終使用コンポだけが残っている場合も、別のコンポ項目がアクティブな場合も同様。選択中のキーを別のキーに替えても、レイヤーとレイヤー以外の選択の有無が同じなら区別できない。キーを編集するときは操作側で対象キーも再照合する。

## 寿命・停止契約（identity / shutdown）

**handle は identity token であり pointer ではない**: `Project` は project index + file path、`Item`/`Comp` は `AEGP_GetItemID` の安定 ID、`Layer` は comp + `AEGP_GetLayerID`（"never changes during the lifetime of the project"）を保持する。`AEGP_*H` の生 pointer は dispatch 内にしか存在せず、全メソッドが呼出毎に AE メインスレッド上で新鮮な handle を再解決する。これは SDK Guide "Data Types" の「callback をまたぐ handle キャッシュは推奨しない」という指針と一致する。

**削除と Undo** では、操作のたびに ID を再解決する。safe API、AE UI、Undo、ExtendScript のどこで削除した場合も、解決できなければ `AeError` を返す。Undo で同じ ID と照合に必要な値が戻った場合に限り、以前のハンドルを再び使用できる。

**プロジェクトの同一性**は、同一セッション内の `Project`、`Item`、`Comp`、`Layer` に対して `==` で比較できる。AEGP は固有のプロジェクト ID を提供しない。取得時の順番とパスに加え、同じパスを開き直した場合も検出するため、プロジェクトとルートフォルダーのアドレス値を照合する。保存の有無を問わず項目のアドレス値も比較する。値は比較専用で、生ハンドルとして保持したり外部に渡したりしない。保存でパスが変わった場合や、Undo で同じ ID が戻っても照合用の値が変わった場合、以前の選択との比較は不一致になる。すべての値が再利用されると、別のプロジェクトを識別できない。セッションをまたいだ保存先の識別には使えない。

**編集直前の再照合**では、内部の `Comp::resolve_active` がプロジェクトを 1 件だけ開いていること、取得時のコンポと現在のアクティブ項目、最終使用コンポの一致を調べる。さらに同じコールバックで項目を再解決し、取得したコンポを最終使用コンポと照合する。ここまでは選択コレクションを読まない。対象が変わった場合は処理を見送り、SDK が失敗した場合はエラーを返す。レイヤー操作では続けて選択を読み直す。プロパティやキーの操作には、操作ごとにストリームやキーの追加照合が必要になる。

初回保存を挟むと選択表示の再確認が必要になる。既存の `Comp::set_selected_layers` に保存前のレイヤーを明示的に渡した場合は、その所属コンポと指定先がともに同じコンポへ再解決できれば選択できる。

**Dispatcher の停止**: plugin の death hook で `Dispatcher::shutdown` が走り、(1) 以後の `AeContext::call` は `AEGP dispatcher shut down` で即失敗、(2) queue に残った job は実行せず全 worker を error で解放、(3) enqueue+wake は shutdown と同一 mutex で順序付けられ、解放済み `Ae` への `AEGP_CauseIdleRoutinesToBeCalled` は起きない。plugin パネルや worker が death 後に `AeContext` clone を保持していても安全に失敗する。shutdown は `PluginState::drop` が field 解放より先に明示実行するため、`death_hook`/`StateGuard`/panic unwind の全経路で `Ae` suite 解放前に dispatcher が止まる。

**設計比較（SDK 正本で再検証済み）**:

- *ID 再解決（採用）* — `AEGP_GetLayerID`/`AEGP_GetLayerFromLayerID`（LayerSuite9）と `AEGP_GetItemID` + project 全域 flat 列挙（ItemSuite9、folder 内容を含む）で、item/layer/comp の逆引き再解決を実現。project は index、パスと比較専用の値を照合する。UI、Undo、スクリプト経由の削除後も生ハンドルを持ち越さない。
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

`Layer::id()` は AE を呼び出さずに取得済みの `LayerId` を返す。`LayerId::raw()` で数値を取得できる。異なるプロジェクト間では同じ値を取り得るため、所属も含めて比較するときは `Layer` 同士を照合する。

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

## タイムラインの選択と時間イーズ

`aepic_core::model::temporal` の型を使う。既存の `selected_layers` と `property_keyframes` の返り値は変わらない。

- `Comp::timeline_selection(ctx)` はレイヤー、プロパティ、明示選択されたキーを `TimelineItem` で区別する。選択が空なら空の配列、未対応の項目があればその位置に `Unsupported`、取得できなければ `Err` を返す。選択キーは同じメインスレッド呼び出しの中で読み取る。項目やストリームの種類が不明、または範囲外ならエラーを返す。既知の未対応項目と区別する。
- `Layer::temporal_key(ctx, property, index)` は選択に関係なく 0 始まりの index で 1 キーを取得する。対象は一次元の `Property::Opacity` と `Property::Rotation`。空間値、分離軸、エフェクト、マスク、汎用ストリーム参照には対応しない。
- `TemporalKey::state()` の `stored_value` はキーの格納値。時刻を指定した評価値は `Layer::property_value` で取得する。入側と出側の補間、速度、影響度、時間補間の連続・自動設定、式の有無も確認できる。速度と影響度は SDK の単位のまま返す。
- `key.set_ease(ctx, Side::Outgoing, ease)` は出側、`Side::Incoming` は入側の既存ベジェの速度と影響度を変更する。補間種別は変更しない。連続・自動補間、式が残るキー、ロックされたレイヤーでは変更を拒否する。速度は有限値、影響度は正の有限値を受け付ける。SDK の型宣言から影響度の上限は確認できない。画面のパーセント表示には換算せず、AE が受け付けた値を再取得して照合する。
- 読み取り時にプロジェクトが 1 件でなければ書き込めない。書き込み直前に選択操作と共通の `Comp::resolve_active` でプロジェクト、アクティブ項目と直近のコンポを再照合する。対象のレイヤーと組み込みプロパティを再取得し、`AEGP_GetUniqueStreamID` の値、index、時刻の分数、格納値、両側の補間とイーズを照合する。選択から取得したキーでは、明示選択したレイヤーの ID 集合と対象キーの選択も確認する。他のキーやプロパティを含む選択全体の照合は呼び出し側で行う。
- プロジェクト、ルート、項目とストリームの識別情報がすべて再利用された場合、同じ位置に同じ状態で作り直したキー、前面ビューアや OS のフォーカスは判別できない。書き込みや再取得が失敗した場合、または照合結果が異なる場合はエラーを返す。変更済みの可能性があるため、再実行前に AE で確認する。

次の例では選択項目がキー 1 件だけのとき、出側の速度をゼロにする。呼び出し側が `AeContext::with_undo_group` で取り消しの単位を決める。

```rust
use aepic_core::{AeContext, Comp, Result};
use aepic_core::model::temporal::{Side, TimelineItem};

fn stop_outgoing(ctx: &AeContext, comp: &Comp) -> Result<()> {
    let selected = comp.timeline_selection(ctx)?;
    let [TimelineItem::Keyframe(key)] = selected.as_slice() else { return Ok(()) };
    let key = key.clone();
    let mut ease = key.state().outgoing.ease;
    ease.speed = 0.0;
    ctx.with_undo_group("Stop outgoing speed", move |main| {
        key.set_ease(main, Side::Outgoing, ease)?;
        Ok(())
    })
}
```

実機試験では同名の別レイヤーを用意し、未選択・複数選択・途中でキーを削除した場合も確認する。採取前後の選択とキー、片側変更後の逆側と対象外の値、Undo 後の復元を比較する。SDK を使わない単体試験ではホスト上の動作は判定できない。

## 型付き TS ブリッジ（route C）

`scripts/*.ts` の `export function` は build 時に型検査・ES3 変換・Rust stub 生成され、`generated::scripts::<snake_case>(&ScriptContext, ...)` で呼ぶ。型写像: `string`/`number`（→ Rust `f64`。ExtendScript に整数/実数の区別はない）/`boolean`/`T|null`→`Option<T>`/`T[]`→`Vec<T>`/plain object→生成 serde struct（camelCase は `serde(rename)` で往復）/`Record<string,T>`/明示 `any`→`serde_json::Value`。union・tuple・function・非ローカル object 型は build エラー。

## CLI

`aepic doctor` / `aepic new <dir>` / `aepic build [--install|--release|--e2e]` / `aepic test [--unit|--e2e]`（bare `aepic test` = `--unit`）/ `aepic package` / `aepic --version`。
