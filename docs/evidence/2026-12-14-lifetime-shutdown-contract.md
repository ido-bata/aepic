# 寿命・停止契約の検証記録（issue #40）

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
- 境界: AEGP に invalidation 通知・validity query がないため、AE UI 削除・Undo・
  ExtendScript・project close は観測不可。これらの後の handle 利用は best-effort
  （`docs/api-reference.md` の「寿命・停止契約」節に明記）。`call(f)` escape hatch は
  呼出側責任。再 resolve した別ハンドルとは invalidation chain が繋がらない。
- 検証: `lifetime.rs` の単体テスト（root/child/parent の伝播・kill 伝播・兄弟非伝播）。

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
