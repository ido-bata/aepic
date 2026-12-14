# Handle identity モデルの設計・検証記録（issue #48）

> `docs/evidence/2026-12-14-lifetime-shutdown-contract.md` の AC2
> （pointer + invalidation 木）を置き換える現行契約。本書は SDK 正本
> （`AE_GeneralPlug.h` + SDK Guide）との照合結果と、実 AE での検証を記録する。

## SDK 事実（ヘッダ・公式ドキュメントで確認）

| 事実 | 根拠 |
| --- | --- |
| `AEGP_LayerSuite9::AEGP_GetLayerID` / `AEGP_GetLayerFromLayerID` が存在し、layer ID は "never changes during the lifetime of the project" | `AE_GeneralPlug.h` LayerSuite9、SDK Guide Data Types |
| `AEGP_ItemSuite9::AEGP_GetItemID`（out のみ）、`GetFirstProjItem`/`GetNextProjItem` は folder 内容を含む flat stream、`AEGP_GetItemParentFolder` あり | ItemSuite9 |
| **ID→handle の逆引き API は存在しない**（`AEGP_RQM_ItemId` は render queue 専用） | ProjSuite/ItemSuite 全関数の監査 |
| project の安定 ID は存在しない。identity は index + file path が限界 | ProjSuite6 監査 |
| `AEGP_GetCompLayerByIndex` / `AEGP_GetLayerIndex` は **0-based・0 = topmost** | SDK Guide LayerSuite9（"Zero is the foremost layer"） |
| `AEGP_SetSelection`（CompSuite13）+ `AEGP_NewCollection`/`CollectionPushBack`（CollectionSuite2）で comp 選択を設定可能。collection は adopt されないので呼出後 dispose | CompSuite13 / CollectionSuite2 ヘッダコメント |
| `AEGP_NewProject` は存在するが名称を取れず、現行 project を保存せず閉じる。project close の AEGP API は存在しない | ProjSuite6 監査 |
| SDK Guide "Data Types": handle を callback を跨いで cache しないこと | SDK Guide |

## 採用モデル: identity token + 呼出毎再解決

`AEGP_*H` pointer は dispatch 内にしか存在しない。handle 型は identity のみ保持:

- `Project` = `{ index, path, anchor? }` — `AEGP_GetProjectByIndex` で
  再解決し、保存済み project は path を毎回照合。untitled project は
  `UntitledAnchor { proj_ptr, root_ptr }`（pointer 値・compare-only）を
  追加照合（#50、`docs/evidence/2026-12-14-untitled-project-identity.md`）
- `Item` = `{ project, ItemKey }` — `RootFolder` または
  `AEGP_GetItemID` + 取得時 `AEGP_ItemH` 値の ptr hint（untitled のみ照合）。
  再解決は project の flat item stream を走査して ID 一致を探す
- `Comp` = item を backing に持つ（comp は project item そのもの）
- `Layer` = `{ comp, layer_id }` — comp 解決後 `AEGP_GetLayerFromLayerID`

効果: safe API・AE UI・Undo・ExtendScript の**全経路**で削除されても、
次の呼出は再解決に失敗して clean `AeError`（"…no longer exists…"）を返し、
stale pointer が SDK に届かない。Undo による削除復元は同じ ID が
復活するため handle が正しく復帰する。

検討して不採用とした代替:

- **短寿命借用**（dispatch 境界で handle 失効）— idle callback を跨いで
  `Comp` を保持する通常 plugin パターンを拒否するため不採用
- **pointer cache + invalidation 木**（#40 初版）— SDK の「handle を
  cache するな」指針に反し、かつ UI/Undo/ES 経由の削除を観測できない
  ため保証が不完全だった

残余だった未保存 project 同士の遷移は #50 で実機計測のうえ untitled
anchor（root folder pointer 照合 + item ptr hint）を実装し、誤再束縛を
防止した。記録: `docs/evidence/2026-12-14-untitled-project-identity.md`。

## 検証（実 AE 2027、examples/layerbatch e2e）

- `stale_layer_probe`: comp + null layer を safe API で作成 → handle 保持 →
  ExtendScript で layer 削除 → `layer.name`/`layer.index` が
  `layer no longer exists in its comp` で失敗。続けて comp item 自体を ES で
  削除 → `comp.num_layers` が `project item no longer exists` で失敗。
  layer 削除直後は comp が `num_layers=0` で生存することも確認
- `select_layers_native`: `Comp::set_selected_layers`（`AEGP_SetSelection`）
  で 2 層選択 → ES DOM で `layer.selected` を観測。空 slice で選択解除
- 全 e2e PASS（rename / opacity / keyframe ramp / OS undo / UI click・key /
  background duplicate / session lifecycle）

## 副次的に発見・修正した実不具合

- **layer index が 1-based と誤実装されていた**（SDK は 0-based・0=topmost）。
  `Comp::layers` が `1..=n` を回し範囲外 index で `U_ReportFailedVerification`
  の modal dialog を起こし main runloop を凍結。`Comp::layer` は FFI 前に
  `AEGP_GetCompNumLayers` で bounds check するよう修正。実 AE e2e でのみ
  顕在化する latent bug だった
- `AEGP_GetLayerFromLayerID` は不明 ID に対し null ではなく非ゼロ A_Err を
  返す → not-found を明示的にマップ
