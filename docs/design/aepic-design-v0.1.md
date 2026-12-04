> この文書は foundation handoff で提供された元設計書の原文保存である。要求・非目標・設計意図の保存が目的であり、技術仮説が実証済みであることを意味しない。現行の正本は [../architecture.md](../architecture.md)、[../specs/](../specs/)、[../adr/](../adr/) および GitHub Issues を参照。

# aepic 設計書（v0.1 / macOS PoC）

## 1. 概要・目的・スコープ

### 1.1 コンセプト

`aepic` は、Adobe After Effects 向けの **AEGP（General Plug-in）＋ドッキングパネル型ツール** を、セットアップ直後から最小構成でビルド・配置・自動検証できる Rust 製フレームワークおよびテンプレート基盤である。`bolt-cep` の「設定ファイル1枚とCLIコマンドで初期状態が完成する開発者体験（DX）」を、ネイティブ SDK プラグインで再構築する。

### 1.2 設計目的

* **性能と機能の最適解を最初から選ぶ:** CEP やスクリプトの遠回りな橋渡し・性能制約を排し、AE SDK（AEGP）の速度と柔軟性を標準スタックにする。
* **AI による一貫自律開発の実現:** 言語・型空間を Rust に集約し、安全な高レベル API と自動検証コマンドを提供することで、AI が設計・実装・修正・実機確認までを壊さず完走できるガードレールを作る。
* **環境構築と OS 固有処理の隠蔽:** `aepic.toml` を唯一の単一ソース（Single Source of Truth）とし、PiPL リソース生成・バンドル組み立て・署名・配置・TS 変換をフレームワーク側に閉じ込める。

### 1.3 スコープと非目標（Non-Goals）

| 区分 | 対象 | 方針・理由 |
| --- | --- | --- |
| **対象（In Scope）** | AEGP ベースのツール・ワークフロー・パネルプラグイン | コンポ・レイヤー・キーフレーム・プロジェクト操作、外部連携、UI 提供 |
| **対象（PoC 優先）** | macOS（Apple Silicon 優先） | AppleScript / `ae-a8n` / 標準出力キャプチャ等による自動デバッグの優位性を優先 |
| **対象外（Out of Scope）** | エフェクトプラグイン（PF / ピクセル処理・GPU・MFR） | 設計要件とテスト基盤（`potistudio/aexlo` 等）が別領域のため明確に棲み分ける |
| **PoC 後回し** | Windows（`.aex` / `HWND`）、Universal Binary、公証（Notarization）、ホットリロード、完全な日本語 IME 対応 | 抽象境界のみ用意し、macOS での垂直貫通後に拡張する |

---

## 2. 技術スタックと役割分担

| レイヤー | 採用技術 | 採用理由・役割 |
| --- | --- | --- |
| **本体・ビジネスロジック** | Rust（`cdylib`） | メモリ安全性、厳格な型チェック（AI の自己修正ループ短縮）、ネイティブ実行速度 |
| **ネイティブ UI** | `cpui` / `cpui-render` | イミディエイトモードで状態同期が容易。CPU 合成のため AE 本体の GPU コンテキスト（Metal / CUDA 等）と競合しない |
| **SDK バインディング** | ローカル AE SDK `Headers/` + `bindgen` | Adobe ライセンスを遵守し SDK 本体・生成物を非同梱化。C ヘッダのみ参照 |
| **PiPL リソース生成** | 純 Rust バイナリ生成（`pipl` 相当） | macOS の旧 `Rez` ツールや SDK 付属 `.r` 定義への依存を排除 |
| **macOS ビュー結合** | `objc2` / `objc2-app-kit` + `CALayer`（`IOSurface`） | AE が所有する親 `NSView` 上にカスタムサブビューを安全に埋め込む |
| **SDK 穴埋めスクリプト** | TypeScript + `types-for-adobe` → ES3 バンドル | AEGP に API が無い／煩雑な領域のみ型付き TS で補完し、Rust へ型安全に露出 |
| **実機 E2E・自動デバッグ** | `ido-bata/ae-a8n` + `ido-bata/ae-devtools` | 実 AE プロセスを無人駆動し、操作結果とプラグイン挙動を自動アサーション |

---

## 3. アーキテクチャとクレート構成

フレームワーク本体（`aepic` ワークスペース）は責務ごとに 5 つのクレートへ分離し、プラグイン開発者および AI が触れる API サーフェスを最小限に保つ。

| クレート | 責務 | 主な公開対象 |
| --- | --- | --- |
| **`aepic-sys`** | ローカル AE SDK の `Headers/` から `bindgen` で FFI バインディングを生成・キャッシュ | `aepic-core` / `aepic-panel`（内部専用） |
| **`aepic-core`** | AEGP 安全ラッパー（RAII 解放、Undo グループ管理、メインスレッドディスパッチャ、`catch_unwind`、TS 実行ブリッジ） | プラグイン開発者・AI |
| **`aepic-panel`** | `AEGP_PanelSuite` 連携、OS ウィンドウ埋め込み（macOS `NSView`）、`CPUI` 描画・入力・ショートカット仲介 | プラグイン開発者・AI |
| **`aepic-build`** | `build.rs` から呼ぶビルドエンジン（`aepic.toml` 読込、PiPL `.rsrc` 生成、TS 型チェック・ES3 変換・Rust スタブ生成） | プラグインの `build.rs` |
| **`aepic-cli`** | プロジェクト生成、SDK 診断、`.plugin` バンドル組み立て・署名・配置リンク、L1/L2 テスト実行 | 開発者・CI・AI エージェント |

---

## 4. 主要コンポーネント詳細設計

### 4.1 Adobe AE SDK 非同梱・ローカル解決（`aepic-sys` / `aepic-cli`）

リポジトリ・テンプレート・配布クレートのいずれにも Adobe のヘッダおよび生成済みバインディングを含めない。

1. **探索優先順位:**
1. 環境変数 `AESDK_ROOT`
2. マシン単位設定ファイル `~/.config/aepic/config.toml`（リポジトリ管理外）
3. 標準的な展開先の自動検出（`~/Downloads/AfterEffectsSDK*` 等）


2. **検証対象（`aepic doctor`）:** `Headers/` 配下の必須ヘッダ（`AE_GeneralPlug.h`, `AE_GeneralPlugPanels.h`, `AE_Effect.h` 等）の存在と SDK バージョンを検査する。未検出時は公式ダウンロード先と登録手順を案内する。
3. **ビルドキャッシュ:** `bindgen` の生成結果はターゲットおよび SDK バージョンハッシュ単位でキャッシュし、2 回目以降のインクリメンタルビルドを高速化する。

```toml
# ~/.config/aepic/config.toml
[sdk]
after_effects = "/Users/you/sdk/AfterEffectsSDK_2025/Examples"

```

### 4.2 安全な AEGP 抽象層（`aepic-core`）

生 AEGP の危険領域をフレームワーク内部に完全に隔離する。

* **FFI パニック遮断:** すべての AE エントリポイント・フック・コールバックを `std::panic::catch_unwind` で自動ラップし、Rust 側のパニックが C++ ホスト（AE 本体）へ漏れて即死するのを防ぐ。エラーはログとパネル状態へ返却する。
* **メインスレッド実行の型保証:** AEGP 操作には `!Send` なコンテキストトークン（`AeContext<'a>`）を要求する。
* パネルの UI イベント内（Cocoa メインスレッド）では同期的に `AeContext` を取得し、`ctx.undo_group("ラベル", |ae| { ... })` 内で直接実行できる。
* バックグラウンドスレッド（ファイル I/O・外部プロセス・非同期処理）からの操作はチャネルへタスクを積み、事前に退避した `AEGP_CauseIdleRoutinesToBeCalled()` で AE を起床させ、`IdleHook` 内で安全に一括実行する。


* **RAII リソース管理:** `AEGP_MemHandle` や文字列・スイートポインタ等の `Dispose` を `Drop` トレイトで自動化し、リークを防止する。

### 4.3 macOS パネル・CPUI 統合層（`aepic-panel`）

AE 本体が Cocoa メインランループと親ビューを所有するため、`cpui` 標準の `winit` ループは使用せず、埋め込みアダプタを構築する。

1. **パネル登録:** 起動時に `AEGP_CommandSuite` で `Window` メニューへ項目を追加し、`AEGP_PanelSuite1` の `AEGP_RegisterCreatePanelHook` を登録する。
2. **カスタムビュー配置:** `CreatePanelHook` で渡される `AEGP_PlatformViewRef`（macOS では親 `NSView*`）に対し、`objc2` で定義したカスタム `NSView` サブクラス（`AepicPanelView`）を全面フィットで `addSubview:` する。
3. **描画パイプライン:** `cpui` のフレーム評価および `cpui-render` のオフスクリーン合成結果（`IOSurface` またはピクセルバッファ）を取得し、layer-backed な `AepicPanelView` の `CALayer.contents` へ転送する。
4. **オンデマンド再描画:** 入力イベント受信・リサイズ・AE 状態変更時のみフレームを評価・転送し、アイドル時の CPU 負荷を 0% に抑える。
5. **入力とショートカット制御:**
* マウス（`mouseDown:` / `mouseMoved:` / `scrollWheel:`）とキーボード（`keyDown:`）を `CPUI` の入力イベントへ変換する。
* **ショートカット透過ルール:** テキスト入力ウィジェットにフォーカスがある場合のみキーイベントを消費し、それ以外は `nextResponder` へ流すことで、Space 再生や Cmd+Z が確実に AE 本体へ届くようにする。



### 4.4 型付き TS 補完ブリッジ（`scripts/` → `src/generated/scripts.rs`）

AEGP に存在しない、または極端に冗長な操作（複雑なシェイプ構造・一部テキストやエクスプレッション・環境情報取得など）のみを TypeScript で補完し、境界の文字列組み立てを廃止する。

1. 開発者（または AI）は `scripts/helpers.ts` に `types-for-adobe` の型を使って関数を `export` する（入出力は JSON シリアライズ可能な型に限定）。
2. `build.rs`（`aepic-build`）が以下を自動実行する:
* `tsc --noEmit` による型検証。
* ES3 ターゲットへのトランスパイル＆単一バンドル化（JSON ポリフィル含む）。
* エクスポート関数のシグネチャ解析と、対応する Rust 構造体・呼び出し関数（`src/generated/scripts.rs`）の自動生成。


3. 実行時はバイナリ埋め込み済みスクリプトを `AEGP_ExecuteScript` 経由で呼び出し、返却 JSON を `serde` でデシリアライズして `Result<T, ScriptError>` として返す。

### 4.5 macOS `.plugin` バンドル生成と CLI（`aepic-cli`）

`aepic build --link` の実行で以下のバンドルを自動生成し、開発用プラグインディレクトリへシンボリックリンクを張る。

```text
target/aepic/<PluginName>.plugin/
└── Contents/
    ├── Info.plist              # aepic.toml から生成
    ├── PkgInfo                 # "eFKTFXTC" 固定
    ├── MacOS/
    │   └── <PluginName>        # cargo build (cdylib) 出力をリネーム配置
    └── Resources/
        └── <PluginName>.rsrc   # aepic-build が純 Rust で生成した PiPL

```

* **自動 Ad-hoc 署名:** バンドル組み立て直後に `codesign --force --deep --sign - <PluginName>.plugin` を実行し、Apple Silicon 環境でのロード拒否を回避する。
* **リンク配置:** `/Library/Application Support/Adobe/Common/Plug-ins/7.0/MediaCore/`（または `aepic.toml` 指定先）へシンボリックリンクを作成し、再ビルド直後に実 AE 検証へ移行できるようにする。
* **主要 CLI コマンド一覧:**

| コマンド | 動作 |
| --- | --- |
| `aepic doctor` | ローカル AE SDK・AE インストール先・Node/TS ツール・`ae-a8n` 環境を診断 |
| `aepic new <name>` | テンプレート展開・初期設定生成（セットアップだけで初期状態が完成） |
| `aepic build [--link]` | TS 検証＆ES3 変換・スタブ生成・PiPL 生成・ビルド・`.plugin` 化・Ad-hoc 署名・リンク |
| `aepic test [--unit | --e2e]` | L1（`cargo test` + `tsc`）および L2（`ae-a8n` 実機 E2E）の実行と構造化レポート出力 |

---

## 5. テンプレート構成と初期 PoC 仕様

### 5.1 生成されるプロジェクト構造

```text
my-aepic-plugin/
├── aepic.toml                # 単一メタ設定（ID・パネル名・メニュー・スクリプト設定）
├── AGENTS.md                 # AI 向け開発規約（編集対象ファイル、API 制約、検証手順）
├── Cargo.toml                # aepic-core / aepic-panel / cpui 等への依存
├── build.rs                  # aepic_build::run() の呼び出しのみ
├── src/
│   ├── lib.rs                # aepic::plugin!(MyPlugin) によるエントリ登録
│   ├── ui.rs                 # CPUI パネル描画・UI 状態・イベント発火
│   ├── actions.rs            # AEGP 操作（AeContext / Undo グループ使用）
│   ├── logic.rs              # AE 非依存の純粋ロジック（cargo test 対象）
│   └── generated/            # 自動生成・git 管理外
│       └── scripts.rs        # scripts/helpers.ts に対応する型付き Rust 関数群
├── scripts/
│   ├── tsconfig.json         # types-for-adobe/AfterEffects を参照
│   └── helpers.ts            # SDK 穴埋め用の型付き ExtendScript 関数群
└── tests/
    ├── logic_test.rs         # L1: AE 起動不要の単体テスト
    └── e2e/
        └── smoke.spec.ts     # L2: ae-a8n + ae-devtools による実 AE スモークテスト

```

### 5.2 `aepic.toml` スキーマ（最小定義）

```toml
[plugin]
name = "My Tool"
match_name = "AEPIC_MyTool"
identifier = "com.example.mytool"
version = "0.1.0"

[panel]
title = "My Tool"
menu = "Window"
default_size = [320, 480]

[scripts]
entry = "scripts/helpers.ts"
target = "es3"

[dev]
ae_plugins_dir = "auto"

```

### 5.3 初期テンプレートの「3 導線」貫通サンプル

生成直後の初期プロジェクトには、AI が以降の機能実装でそのまま拡張できる 3 本の垂直導線を標準搭載する。

1. **導線 A（CPUI 描画＆ローカル状態）:** `src/ui.rs` にボタン・カウンタ／テキスト表示・ステータス行を描画し、クリックイベントを Rust 側で処理する。
2. **導線 B（Rust → AEGP 直接操作）:** `src/actions.rs` でアクティブコンポを取得し、Undo グループ付きでヌルレイヤーを 1 つ作成する。
3. **導線 C（Rust → 型付き TS 補完呼び出し）:** `scripts/helpers.ts` の `export function getAeEnv(): { version: string; activeComp: string | null }` を `generated::scripts::get_ae_env(&ctx)` で呼び出し、パネル上に表示する。

### 5.4 `AGENTS.md` の役割

テンプレートに同梱する `AGENTS.md` には、AI エージェントが迷わず安全に実装できるよう以下を明記する。

* 編集してよいファイル（`src/ui.rs`, `src/actions.rs`, `src/logic.rs`, `scripts/helpers.ts`, `tests/`）と触らないファイル（`src/generated/`, `build.rs`）。
* 「原則 AEGP（`actions.rs`）で書き、SDK 非対応領域のみ `scripts/helpers.ts` へ逃がす」という判断基準。
* 変更後は必ず `aepic test --unit` → `aepic build --link` → `aepic test --e2e` の順で検証するルール。

---

## 6. テスト・自動デバッグ戦略

| 層 | コマンド | 対象 | 所要時間 | 役割 |
| --- | --- | --- | --- | --- |
| **L1: 静的＆ロジック検証** | `aepic test --unit` | `cargo check` / `cargo test`（`logic.rs`） / `tsc --noEmit` / ES3 バンドル検証 | 数秒 | AE を起動せずに型破綻・計算バグを即検出する AI の主修正ループ |
| **L2: 実機 E2E 検証** | `aepic test --e2e` | `ae-a8n` + `ae-devtools` による実 AE 起動・コンポ作成・プラグイン実行・状態アサーション | 十数秒〜 | `.plugin` ロード成功・パネル存在・導線 B/C の実結果・クラッシュ有無を保証する最終ゲート |

* デバッグビルドではプラグイン内部のログを標準出力および一時ログファイルへ構造化出力し、`ae-a8n` テストランナーが失敗時の診断情報（パニックメッセージ・AEGP エラーコード・スクリプト例外）をそのまま AI へ返せるようにする。

---

## 7. 技術リスクと対策

| リスク | 発生箇所 | 影響 | 対策 |
| --- | --- | --- | --- |
| **`CPUI` の埋め込み API 未整備** | `aepic-panel` | `winit` 前提のためホスト `NSView` へ直接描画できない可能性 | スパイク B で内部クレート境界を最優先検証。未公開なら `cpui` を薄くパッチ／フォークしてオフスクリーン描画出力口と入力注入口だけ露出させる |
| **ショートカット奪い合い・フォーカス不整合** | `aepic-panel` | Space 再生や Cmd+Z がパネルに吸われて AE 操作性が著しく低下 | `AepicPanelView` の `keyDown:` でテキスト編集中のみ消費し、それ以外は `nextResponder` へ確実に委譲する |
| **日本語 IME（確定前文字列）の挙動** | `aepic-panel` | テキスト入力欄での日本語変換が不安定になる | PoC では英数字入力を先行完了させ、次フェーズで `NSTextInputClient` プロトコルを `AepicPanelView` に実装する |
| **AE SDK バージョン差による `bindgen` 破綻** | `aepic-sys` | 利用者のローカル SDK 世代違いでコンパイル失敗 | `AEGP_PanelSuite` 等、実際に使う最小限のヘッダ・シンボルのみ allowlist 指定して `bindgen` 対象を絞る |
| **開発中の AE 再起動コスト** | 開発ループ全般 | Rust 修正ごとの実機確認が重くなる | 純粋ロジックを `logic.rs` に分離して L1 で 9 割検証し、L2 は `ae-a8n` で無人自動化。将来的に極薄ローダー＋動的ライブラリ分離でホットリロードを検討 |

---

## 8. PoC 実装ロードマップ

リスクの高い境界から順に、3 つのスパイクで垂直貫通させてからテンプレートへ切り出す。

| フェーズ | 実施内容 | 完了条件（Definition of Done） |
| --- | --- | --- |
| **Spike A: SDK 解決＆最小パネル** | `aepic-sys`（ローカル `AESDK_ROOT` 参照 `bindgen`）＋純 Rust PiPL＋`AEGP_PanelSuite` で macOS の空 `NSView` パネルを生成 | 手元 macOS の AE に `.plugin` がロードされ、ドッキング可能な単色パネルが表示され、クリックでアクティブコンポにヌルレイヤーが 1 つ生成される |
| **Spike B: CPUI 埋め込み結合** | `cpui` / `cpui-render` の埋め込みアダプタ実装、`AepicPanelView`（`CALayer` / `IOSurface` 転送＋入力＆ショートカット透過） | パネル上に `CPUI` のボタン・テキストが鮮明に描画され、ボタン押下で AEGP 操作が走り、非フォーカス時の Space / Cmd+Z が AE 本体へ届く |
| **Spike C: TS ブリッジ＆自動 E2E** | `aepic-build` の TS→ES3 変換＆Rust スタブ自動生成、`ae-a8n` + `ae-devtools` スモークテスト統合 | 導線 A / B / C の 3 本がすべて型安全に動作し、テストコマンド 1 本で L1・L2 が自動パスする |
| **PoC 完成: テンプレート＆CLI 化** | `aepic-cli`（`doctor` / `new` / `build --link` / `test`）とテンプレート（`aepic.toml` / `AGENTS.md`）を切り出し | 新規ディレクトリで `aepic new` → `aepic build --link` → `aepic test` の 3 コマンドだけで初期プラグインの起動と E2E 成功を再現できる |

### PoC 完了後の拡張マイルストーン

1. **macOS 実用化:** `NSTextInputClient` による日本語 IME 対応、Universal Binary（`arm64` + `x86_64`）化、`aepic package` による署名・Notarization 自動化。
2. **Windows 対応:** `aepic-panel` へ `HWND` バックエンド（`BitBlt` / `SetDIBitsToDevice` または Direct2D）と `.aex` ビルド・配置リンクを追加。
3. **開発速度向上:** デバッグ時のみ有効な「極薄ホストプラグイン＋実体動的ライブラリ再読込」によるホットリロード機構の導入。