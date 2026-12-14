# 寿命・停止契約の検証記録（issue #40）

> **Superseded（issue #48）**: AC2 の handle 設計は SDK 前提の再検証で誤りが
> 判明し、pointer+invalidation から **identity 保持・呼出毎再解決**へ再設計
> された。現行契約は `docs/api-reference.md` §寿命・停止契約 と
> `docs/evidence/2026-12-15-handle-identity.md` を参照。本書の AC1
> （dispatcher shutdown）と AC3/AC4 は引き続き有効。

対象: dispatcher shutdown 契約と `Item`/`Comp`/`Layer` の handle invalidation。
実装は PR #41（branch `40`）。ここでは受入条件ごとの検証方法と結果を記録する。

## AC1: shutdown/teardown の dispatch 状態遷移

- `Dispatcher::shutdown` を実装。`Inner { queue, shutdown, wake }` の `shutdown` flag を
  enqueue+wake と同一 mutex で更新するため、shutdown と enqueue の競合で
  解放済み `Ae` への `AEGP_CauseIdleRoutinesToBeCalled` が発生しない。
- shutdown 後の `call` は `AEGP dispatcher shut down` で即失敗（AE に触れない）。
- queue に残った job は実行せず、ブロック中 worker を error で全解放。
- `PluginState` drop → `Dispatcher::shutdown`（Drop impl）で plugin death hook 経路を保証。
- 検証: `dispatch.rs` の単体テスト 4 件（`call_after_shutdown_fails_without_touching_ae`、
  `shutdown_releases_blocked_workers` 等）— SDK 非依存で反証可能。

## AC2: handle の寿命・invalidation

- `HandleState`（`model/lifetime.rs`）: `Arc` ベースの有効性ノード木。
  `Item → Comp → Layer` の containment を `parent` で表現し、
  `ensure_alive()` が祖先を辿って dead を検出する。
- `Item::delete` → item node を kill → 派生 `Comp`（`as_comp`/`comp.item()`）と
  配下 `Layer` の全 clone が無効化。`Layer::delete` → layer node のみ kill（兄弟は生存）。
- 無効化後の操作は SDK 呼出前に `AEGP handle is no longer valid` で失敗。
- 境界: AEGP に invalidation 通知・validity query・ID→handle 逆引きがないため、
  AE UI 削除・Undo・ExtendScript・project close は観測不可。それらの後の handle
  利用は safe contract 外（`call(f)` と同じ caller-beware — `docs/api-reference.md`
  「設計比較と境界」節）。
- 検証: `lifetime.rs` の単体テスト（root/child/parent の伝播・kill 伝播・兄弟非伝播・
  intern による同一 pointer 共有・dead node/pointer 再利用時の置換・dead parent 下での
  復活防止・parent 分離）。

## 設計比較の記録（review 再指摘への対応）

「safe API が無効な SDK pointer を渡さない」ことを目標に代替案を比較した:

- **永続 ID 再解決**: `AEGP_GetItemID` は ID を返すが handle へ戻す API が存在しない
  （`AEGP_RQM_ItemId` は render queue 専用型）。Layer に安定 ID はなく index は
  mutation でずれる → **不可**。
- **スコープ付き借用**: dispatch/idle 境界で handle を失効させる方式は、plugin が
  callback を跨いで `Project`/`Comp`/`Layer` を保持する通常の利用形態を拒否する
  → **不採用**。
- **採用: containment invalidation 木 + pointer interning**: safe API 経由の削除は
  必ず node を kill し、全 resolution 経路（`project.item()`/`items()`、
  `comp.layer(i)` の繰返し、`active_comp`/`as_comp`/`comp.item()`/`layer.comp()`）が
  `HandleState::intern` を通るため、同一 AE object を指す全 handle が一つの node を
  共有する。SDK 呼出前に `ensure_alive` が祖先 chain を検査して拒否する。
- **観測不能 mutation の扱い**: 上記比較の通り AEGP には検知手段がなく、どの設計でも
  保証不能。safe contract の対象を「safe API 経由の mutation が invalidate する
  handle の利用」に限定し、safe API 外の mutation 後の handle 利用は
  `call(f)` escape hatch と同じ caller-beware 領域と明記した
  （`docs/api-reference.md` §寿命・停止契約）。

## shutdown/drop 順の修正（review 再指摘への対応）

`PluginState` は `ae: Box<Ae>` を `dispatcher` より先に宣言しており field drop 順で
AE suite が dispatcher shutdown より先に解放される経路があった。`PluginState::drop`
で `dispatcher.shutdown()` を field 解放前に明示実行するよう修正し、
`death_hook`/`StateGuard`/panic unwind の全経路で「worker wake → enqueue+wake →
shutdown」の順序が保たれる。生存 `DispatchHandle` clone による shutdown 後
`AEGP_CauseIdleRoutinesToBeCalled` は `call` の fail-fast で防がれる。

## AC3: パネル再生成・callback/idle hook の panic・寿命境界

- `harness::init`/`register_invoker` は idempotent（HashMap last-wins）— パネル再生成で安全。
- `dispatch_idle_hook`・`create_panel_hook`・`on_idle` は全て `catch_unwind` 済み
  （`plugin.rs`）。plugin panic が AE runloop を巻き込まない。
- e2e の `EXECUTOR` は thread_local + `RefCell<Option<Box<dyn Fn>>>` で、
  plugin code からの panic は `err panic in e2e command executor` に閉じ込められる。
- `DispatchHandle` clone は shutdown flag を共有するため、パネルや worker が
  death 後に `AeContext` を保持していても安全に失敗する。

## AC4: SDK 非依存テスト

- `cargo test -p aepic-core`: dispatch 11 件 + lifetime + 既存 model/property テスト全緑。
- 実 AE での lifecycle 境界は #34 の e2e suite（route B/C・undo・session lifecycle）が
  通過済み。shutdown 経路は plugin death 時のみ発火するため e2e では未踏 —
  単体テストで状態遷移を反証可能にしている。

## 残課題（v0.2.0 スコープ外・既知）

- AE UI/Undo/project close 経由の削除は AEGP では検知不能。必要になれば
  ExtendScript bridge（`app.project` watch）か定期 sweep の別 ticket で対応。
