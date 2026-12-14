# 設計書要求の対応付け監査（issue #34）

対象: `docs/aepic-design-v0.1.md`（v0.1 設計書・要求の正本）。
各要求について 実装 / 公開契約 / 証拠 / 未達・非対象 を対応付ける。
「Spike 完了」や「テスト成功」のみを実用性の証拠とはしない。

## 1. 設計目的（§1.2）

| 要求 | 状態 | 根拠 |
| --- | --- | --- |
| AEGP 優先・CEP 的 DX | ✅ | 3 導線（CPUI state / AEGP direct / typed TS）が template に標準搭載。独立 plugin `LayerBatch` が framework 変更最小で実用機能を実装（`docs/evidence/2026-12-13-independent-plugin-dx.md`） |
| AI 自律開発のガードレール | ✅ | 型付き safe API（`Comp`/`Layer`/`Property`/`Keyframe`）、typed TS bridge（codegen + ES3 lint + strict error）、`aepic test` の L1/L2、plugin! macro による登録面の生成 |
| `aepic.toml` 単一設定源 | ✅ | `aepic-build::project` が validated config を codegen（PiPL/AEGP match name/panel title）へ伝播。rename・不正値拒否を実測（#24, PR #27） |

## 2. スコープ（§1.3）

| 区分 | 状態 |
| --- | --- |
| AEGP ツール/パネル | ✅ 対象通り。comp/layer/keyframe/property/selection/undo を safe API でカバー（`docs/ae-api-matrix.md`） |
| macOS Apple Silicon 優先 | ✅ 実装・検証済み（arm64）。x86_64 は未検証 |
| PF エフェクト | ➖ 非対象（設計通り） |
| Windows / Notarization / ホットリロード / 完全日本語 IME | ➖ PoC 後回し（設計通り）。IME は `ime_active` によるフォーカス routing まで実装済み、`NSTextInputClient` 完全対応は未実装 |

## 3. 技術スタック（§2）

| 要求 | 状態 | 備考 |
| --- | --- | --- |
| Rust cdylib | ✅ | template `crate-type = ["cdylib","rlib"]` |
| cpui 埋め込み（winit 不使用） | ✅ | `aepic-panel` が `NSView` 子ビュー + `CALayer` 描画。Spike B 検証済み |
| ローカル SDK + bindgen、非同梱 | ✅ | `aepic-sys` は SDK を build 時解決。crate package に SDK/binding を含まないことを `cargo package --list` で検査済み（#35） |
| 純 Rust PiPL 生成 | ✅ | `aepic-build::pipl`。`.rsrc` layout をテストで検証 |
| objc2 + CALayer/IOSurface | ✅ | `cpui_host` / `panel_view`。実 AE で描画・入力確認済み |
| TS → ES3 + 型付き stub | ✅ | #33 で analyzer/codegen を再実装。object/array/nullable/Record/any の型写像、camelCase serde rename、失敗時の明示エラー |
| 実機 E2E 自動化 | ⚠️ 一部差異 | 設計は `ae-a8n` + `ae-devtools` 想定だったが、実装は framework 内蔵の file protocol + `aepic test --e2e`（per-plugin trigger・identity handshake・build hash 照合・`key_os` の OS-level 注入）。外部ツール非依存で同等以上の assertion を実現。`ae-a8n` 連携は未実装 |

## 4. コンポーネント（§4）

### 4.1 SDK 非同梱・ローカル解決
- ✅ `AESDK_ROOT` → `~/.config/aepic/config.toml` → 自動検出の優先順位、`aepic doctor` 診断、bindgen キャッシュ。公開 crate にも SDK を含めない（#35 で package 検査済み）。

### 4.2 安全 AEGP 抽象層
- ✅ FFI パニック遮断: `catch_unwind` を callback/executor 境界に配置（#33 で executor に追加、実クラッシュで有効性を実証）。
- ⚠️ **設計との差異（記録）**: 設計は「`!Send` な `AeContext<'a>` を main thread で要求 + channel/idle hook で background 実行」だったが、実装は逆転して `AeContext` が `Send + Sync` で任意 thread から呼べ、内部で dispatcher が main thread へ直列化する。`&Ae`（生 suite）は `!Send` で compile-time に thread 越境を拒否。設計目的（安全性）は同等に達成し、DX は向上。`compile_fail` doctest で契約を固定。
- ✅ RAII: `AEGP_MemHandle`/`Utf16Z`/collection の Dispose を Drop/スコープで管理。#33 で `Utf16Z` の use-after-unlock を修正。

### 4.3 パネル統合
- ✅ Window メニュー登録、`RegisterCreatePanelHook`、`NSView` 埋め込み、オンデマンド再描画、ショートカット透過（text focus 時のみ消費、他は responder chain）。`key_os` で menu key equivalent 層も検証可能。

### 4.4 型付き TS ブリッジ
- ✅ `tsc --noEmit` → ES3 transpile + 単一 bundle（JSON polyfill 同梱）→ signature 解析 → `src/generated/scripts.rs` 生成 → `AEGP_ExecuteScript` + serde。
- ✅ ES3 lint（`Object.keys`/`.forEach`/arrow 等を build 時拒否）、import/export 制約、未知型の明示的失敗（#33）。

### 4.5 バンドル生成と CLI
- ⚠️ **差異**: 設計の `.plugin` + symlink `--link` に対し、実装は `.bundle`（`Contents/MacOS` + `Resources/*.rsrc` + PiPL）を `aepic build --install` でコピー配置。symlink ではないが同等の「再ビルド→即検証」動線。`aepic package` も存在。
- ✅ ad-hoc 署名、`check_release_boundary`（非 e2e binary の protocol 文字列検査）。
- ✅ CLI: `doctor` / `new` / `build` / `test` / `package` / `--version`。

## 5. テンプレート（§5）

- ✅ `aepic.toml` schema（`[plugin]`/`[panel]`/`[scripts]`/`[dev]`）、validated config → codegen。
- ⚠️ 差異: `tests/e2e/smoke.spec.ts` → 実装は `tests/smoke.mjs`（Bun/Node、TS ではない）。機能同等。
- ✅ 3 導線サンプル、`AGENTS.md` の編集境界と検証手順。
- ✅ `src/generated/` は build.rs 生成・git 管理外。

## 6. テスト戦略（§6）

- ✅ L1 `aepic test`（= `--unit`、#33 で bare `aepic test` の意味を確定）: cargo test + tsc + ES3 lint。
- ✅ L2 `aepic test --e2e`: 実 AE 無人駆動。route A/B/C + shortcut + session 保護 + 構造化エラー。失敗時は result protocol 経由で診断情報を返す。
- ✅ debug log: e2e protocol の `err`/`state` が診断情報を担う。

## 7. リスク対策（§7）

| リスク | 状態 |
| --- | --- |
| CPUI 埋め込み未整備 | ✅ 解決（custom NSView + CALayer 転送） |
| ショートカット奪い合い | ✅ responder chain 委譲 + `key_os` で menu equivalent 層を分離検証 |
| 日本語 IME | ◐ `ime_active` routing まで。`NSTextInputClient` 完全対応は PoC 後回し（設計通り） |
| SDK バージョン差 | ✅ bindgen 対象を使用ヘッダに限定、SDK 非依存 shim で build 可能 |
| AE 再起動コスト | ✅ L1/L2 分離 + logic.rs 分離。ホットリロードは非対象 |

## 8. ロードマップ（§8）

| フェーズ | 状態 |
| --- | --- |
| Spike A | ✅ 完了（#1-#4 系） |
| Spike B | ✅ 完了 |
| Spike C | ✅ 完了（#33 で contract 収束） |
| テンプレート & CLI | ✅ 完了（#23-#25 で v0.1.0 受入） |
| 拡張: macOS 実用化 | ⏳ #34 で実用 plugin による API/DX 評価中。IME 完全対応・Universal Binary・Notarization は未着手 |
| 拡張: Windows | ➖ PoC 後（`aepic-panel` の HWND backend 未実装） |

## 追補: 監査後の hardening 修正（同一 stack 内）

本監査の作成後、全 crate の unsafe/FFI 面と dev automation 経路を再レビューし、以下を修正した。いずれも happy path を変えない latent bug / edge case で、独立 plugin 開発と publish 準備の頑健性を上げる。

- **実 AE crash 2 件**（#33）: `PluginState.ae` の dangling `*const Ae`（`Box` 化で解消）、`Utf16Z` の unlock 済み mem handle 受け渡し（Rust buffer 化で解消）
- **resource safety**: `Ae::new` の suite 取得失敗時 leak、`Layer::name` の `source_h` mem handle leak、`Project::name` の NUL 非保証 buffer、`script::read_mem_handle` / `read_mem_bytes` の unlock 欠落、`entry_point_inner` の登録失敗時 `PluginState` leak
- **codegen/analyzer**: param 名が常に `argN` になる bug 修正（生成 stub が実名を持つ）、`export var f = function/arrow` の bridge 対応、optional field の `serde(default)`、Rust keyword 衝突、`export *`/`enum` 等の明示拒否、U+2028/2029 escape、numeric index signature の明示失敗、project tsconfig 読み込みによる推論型の `any` 化を解消
- **build/CLI**: `Info.plist` の XML escape（`plugin.name` に `&`/`<`/`>` を含むと bundle が load 不能だった）、SDK path の inline comment 解釈、PiPL `vers` を `plugin.version` から encode、CLI 引数の missing-value 誤 parse 修正、digit-leading crate 名の無効 lib target 回避、`aepic package` の `HOME` 未設定 panic 解消、`doctor` の SDK resolver 重複を `aepic-sys` 共有実装へ集約、`config.toml` 変更時の bindgen 再実行を保証
- **検証**: `cargo test --workspace` 全緑、`cargo publish --dry-run` で leaf crate の package/verify 成功（下流は未公開上流依存で想定通り失敗）、example `layerbatch` を最新 rev で再生成し named-param stub を確認
- **実 AE で発見・修正した bug**: `Layer::name` が rename 未実施 layer で空文字を返す問題（SDK 仕様では `utf_layer_name` が空の時 `utf_source_name` へ fallback。ProjDumper.cpp 準拠に修正）、`aepic test` の AE process 検出が全 version の `After Effects` を拾う問題（resolved app path で scope）、e2e feature が `AEGP_RegisterIdleHook` を二重登録して AE plugin verification の modal dialog で main runloop を凍結する問題（`PanelSpec::on_idle` 経由で単一 dispatch idle hook に集約）
- **実 AE E2E（AE 2027, macOS）**: `examples/layerbatch` 全項目 PASS（route B AEGP ops・route C typed bridge・OS-level undo・background duplicate・session lifecycle）。template 由来 project（`.tmp/macrotest`）も **2 plugin 同時 resident で全項目 PASS** — click/key 入力・実 undo・error path を含む。`layers_by_name` の smoke 期待値を comp stack 順に修正

## 追補 2: release-0-2-0 review 指摘への対応（2026-12-14 再 open 分）

再レビューで指摘された残存 AC を以下で解消した（branch `34`、PR は release-0-2-0 宛）。

- **生成物の鮮度（#34）**: `aepic_build::plugin::emit` が codegen 入力（`aepic.toml` + scripts entry 配下の全 file、path+内容を FNV-1a で畳み込み）の fingerprint を `src/generated/fingerprint.txt` に記録。toolchain 非搭載環境で committed `src/generated/` snapshot を再利用する build script は `plugin::inputs_fingerprint` で再計算・照合し、stale なら build を panic させる（`examples/layerbatch/build.rs` で実装・実測: stale→panic / fresh→warning 付き再利用 / toolchain 有→再生成で fingerprint 不変）。`inputs_fingerprint` の determinism・入力範囲・scripts dir 外の非対象化を unit test で固定。
- **実用 plugin の実 UI 駆動（#34）**: e2e smoke が `state` protocol の widget `rects` を使い、prefix input への実 click・1 文字ずつの `key` 入力・rename/opacity/ramp/duplicate 各 button の実 click を駆動し、status text と ExtendScript DOM invoker の両面で結果を検証。選択状態は `deselect_all`+`select_layers` でピン留め（AE が duplicate layer を選択し続けるため）。
- **非同期 UI 更新の framework 欠陥（#34 で発見・修正）**: `cpui::App::ui` の `ui.waker()` が no-op で、worker thread 完了後に panel が再描画されない実害を route-A e2e が検出。`CpuiHost` が `Context::set_waker` で実 waker を install し、`PanelBackend::set_wake_sink` → `performSelectorOnMainThread` → `renderFrameFromWake:` で AE メインスレッドの frame を要求する経路を追加。`docs/api-reference.md` と template `AGENTS.md` に `ui.waker()` の契約を記載。example は `background_duplicate` に `Waker` を渡す形に更新し、実 AE で status 遷移 "Duplicating…" → "Duplicated 6 layer(s)" を確認。

## 総括

- **実装済み**: 設計の全 In-Scope 項目。unsafe/FFI/SDK/OS 固有処理は framework 内に封じ込め、plugin 開発者は safe API + typed TS + CLI のみで開発できる。
- **設計からの正当な差異**: `AeContext` の Send/Sync 設計（より安全で DX 良好）、`.bundle` copy install（symlink ではない）、E2E を内蔵 file protocol で実現（外部 ae-a8n 非依存）、`smoke.spec.ts`→`smoke.mjs`。
- **未達（設計上 PoC 後回し）**: Windows、Notarization、ホットリロード、完全日本語 IME、Universal Binary。
- **実 AE 検証済み**: 独立 plugin `examples/layerbatch` と template 由来 project の `aepic test --e2e` が実 AE 2027 で全項目 PASS。2 plugin 同時 resident の共存も確認。
