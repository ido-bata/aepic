# v0.2.0 最終利用者受入 — 独立エージェント実用開発 + 未保存 project 誤操作防止

Date: 2026-12-14
対象: `release-0-2-0` @ `d2bf360`（PR #51 merge 後）。正本は
`docs/aepic-design-v0.1.md` と `docs/evidence/2026-12-14-local-registry-proof.md`。

この文書は 2 つの受入条件を記録する:

1. **公開予定パッケージのみ**（crates.io `version` pin + CLI + 文書）を使う
   独立エージェントが、新規の実用 AE ツールを開発・実機検証できること
2. **未保存 project 切替時の対象同一性**の制約を評価し、危険な誤操作を
   防止できていること

## 1. 独立エージェントによる実用ツール開発

### 環境（公開物のみ・repo source 不使用）

- `aepic-cli 0.2.0` を `docs/evidence/2026-12-14-local-registry-proof.md`
  の隔離 local registry（`cargo package --workspace` の実 `.crate` 346 件、
  crates.io 未公開の aepic 5 crate を含む）から `cargo install`。
  `CARGO_HOME=.tmp/reg-proof/cargo-home` で隔離。
- エージェントには registry install 済み `aepic` バイナリ・生成文書
  （`aepic new` が出す `AGENTS.md`/README 相当）・公開 crate の rustdoc
  のみを提供。framework の repo source・examples/layerbatch は不参照
  （cpui widget API の確認のため `aepic-panel`/`cpui` の `.crate` を
  展開して読んだ点は後述 findings に記録）。

### 成果物: Comp Inspector（`com.aepic.comp-inspector`）

AE ドックパネルの実用ツール。作業場所 `.tmp/indep-agent/comp-inspector/`。

- route A: CPUI state + publish された widget `rects`（e2e の決定的 click）
- route B: `aepic_core` 型付き API — projects/items/comps/layers、
  `Comp::selected_layers`、`set_selected_layers`、shy/locked flag、
  keyframe 数、stream value サンプル（Position/Scale/Rotation/Opacity）
- route C: `scripts/ae.ts` ES5 bridge — `compTime`・`renderQueueCount`・
  `selectedLayerInfo`（comp time と render queue は公開 AEGP binding が
  存在しないため route C が本来の用途。ES DOM observer として AEGP
  selection/flag の独立検証にもなった）
- mutation: Toggle Shy / Toggle Locked / Duplicate Selected（単一 undo
  group、route B）

### 開発過程と検証結果

| 段階 | 結果 |
| --- | --- |
| `aepic new comp-inspector` | scaffold 生成（`aepic.toml`/src/template/`AGENTS.md`） |
| 実装（ui/actions/logic/ae.ts/smoke.mjs） | 公開 API のみで完結。framework への質問・修正要求なし |
| `bun install` → `aepic test`（unit） | **4 passed, 0 failed**。TS pipeline の typecheck/lint 通過 |
| `aepic build --install` | `dist/Comp Inspector.bundle` 組立・AE Plug-ins へ install |
| `aepic test --e2e`（実 AE 2027） | **E2E PASS, 0 failures, ~30 assertions** |

e2e で実機確認された実用操作:

- `select_layers {indices:[0,1]}` → AEGP 選択 2 件、ES DOM が独立に
  `Gamma|0|0;Beta|0|0`（shy/locked/selected）を確認
- 実 `click` で Toggle Shy → AEGP readback `shy:true`、ES readback 一致、
  再 click で `shy:false` に可逆
- Toggle Locked → `locked:true`。Duplicate Selected click → layer 数
  3→5、inspect が `num_layers=5` と property サンプルを一致報告
- `key_os z cmd` で duplicate の undo group が実 AE undo で 3 層へ復帰
- route C: `comp_time`/`render_queue_count` 応答、`session_begin/end` の
  safe-project guard 動作

初回 e2e はテスト側の stale-rects bug（layout 変更後に `state` を
再取得せず古い座標を click）で失敗したが、テスト修正のみで framework
変更不要で green 化した。

### Findings（公開文書・API の不足 — 改善余地として記録）

1. cpui widget set が生成文書に未記載。利用可能 API
   （`ui.list().show()`/`ui.select()`/`ui.slider()`/`ui.checkbox()`/
   `ui.table()`/`Sizing` 等）は `cpui-0.1.4` crate source を読むまで
   不明だった。生成 `AGENTS.md` への widget 一覧追加か facade 化が有効。
2. comp time / render queue の AEGP binding は公開面に存在しない
   （route C の用途どおりだが、inspector 系では頻出の gap）。
3. 生成 stub の `number` は Rust 側 `f64` — AGENTS.md の型対応表に
   Rust mapping の記載がない。
4. scaffold `AGENTS.md` の invoker 一覧が scaffold 例のまま —
   per-project である旨の注記があると誤解を防げる。
5. **e2e 堅牢性**: publish された widget `rects` は最終 frame の layout。
   layout 変更 action 後に `state` を再取得しない click が virtual
   list の hit 領域に落ちると、protocol 全体が無応答になる事象を観測
   （AE 本体は AppleScript に応答）。e2e feature 限定の問題で ship
   される plugin code ではないが、「layout 変更後は `state` 再取得」
   の明記か list hit region/watchdog の強化が望ましい。
6. 軽微: 非 e2e build で harness 専用 invoker が dead-code warning。
   `Comp::duration_secs` は欠損時 `0.0`（`Item::duration_secs` は
   `Option`）で非対称。

## 2. 未保存 project 切替時の対象同一性

詳細は `docs/evidence/2026-12-14-untitled-project-identity.md`、
設計判断は `docs/evidence/2026-12-15-handle-identity.md`。

- **実機計測で危険を実証**: `AEGP_NewProject` による未保存 project A→B
  切替で item ID が `{0,1}` に再開・衝突（id=1 が別 comp）、
  `AEGP_ProjectH` pointer は再利用、untitled name/path は定数
  → 従来モデルでは保持 handle が**別 object に silent rebind** し得た
- **防止策（fail-closed）**: untitled project のみ `UntitledAnchor`
  （root folder `AEGP_ItemH` 値 + project ptr、compare-only）を
  `Project` に記録し毎 resolve で照合。`ItemKey::Id` に ptr hint を
  追加し untitled では ID+ptr 一致を要求。不一致は clean `AeError`。
- **実機検証**: `untitled_rebind_probe` が切替後の保持 `Comp` 呼出を
  `project was replaced by a different project` で拒否。全 e2e 区間が
  untitled project 上で誤検知ゼロ。
- **残余（明記済み）**: malloc レベルの pointer 再利用巧合のみ。
  AEGP が提供する識別信号の限界であり、pointer 比較のみで実現可能な
  最強の heuristic。

## 3. 元設計目的との対応（最終状態）

| 設計目的 | 達成根拠 | 状態 |
| --- | --- | --- |
| AEGP 直・CEP 橋渡しなしの性能/機能 | route B は型付き safe API が `AEGP_*` を直接呼出。route C は AEGP に binding が無い領域のみ（comp time/render queue 等は独立開発でも route C で実用成立を確認） | 達成（範囲: 未対応領域は ae-api-matrix に明記） |
| AI 自律開発のガードレール | 本受入自体が「公開物のみの独立エージェントが scaffold→実装→unit→実機 e2e を無修正で完走」した実証。`aepic test --unit/--e2e`・型付き境界・panic 遮断が実際に機能 | 達成 |
| 環境構築・OS 固有処理の隠蔽 | `aepic new`→`aepic.toml` 1 枚→`aepic build --install`/`aepic test` が PiPL/bundle/署名/配置を生成。独立環境で全工程が再現 | 達成 |

性能・DX の主張は実測範囲に限定: e2e ~30 assertions・unit 4 tests・
実 AE 2027 での完走を確認した範囲であり、大規模 project・長時間運用・
他 AE version での性能は未計測。

## 4. 結論

- 公開予定パッケージ（local registry の `.crate` 群 = publish 対象その
  もの）からの独立エージェント開発が、**新規の実用 AE ツールの開発・
  修正・実機検証まで無修正で成立**することを実証した。
- 未保存 project 切替の誤操作は実機で再現・防止・検証済み。
- 残るのは findings の改善余地（v0.2.x 以降の検討事項）と、user 承認
  待ちの main merge・crates.io publish のみ。
