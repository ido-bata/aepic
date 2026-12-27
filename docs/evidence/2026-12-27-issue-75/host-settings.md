# #75 ホスト設定の取得・解決・追従設計

再監査指摘への対応。**Darkest 固定を撤回**し、AE ホストの現在値を第一の情報源とする動的デザイントークン基盤を設計する。既存の Spectrum/DVA 調査（[ae-reference.md](ae-reference.md)）はフォールバック表と部品寸法の参照資料として維持する。

## 1. 取得経路の棚卸し

対象: aepic が生成する AEGP ドッキングパネルプラグイン（PF 効果プラグインではない）。比較基準 AE: 2027（ローカル）/ SDK ヘッダはローカルの `AeSDK/Examples/Headers`（`kAEGPCompSuiteVersion13=27` 等から AE 26.3+ 時点のものと推定）を一次資料として照合済み。本節の suite 名・version 定数・関数シグネチャ・行番号はすべて当該ヘッダの実測値。

凡例: 取得方法 = **native**（C suite 直叩き）/ **script**（ExtendScript 経由）/ **derived**（取得値からの導出）/ **table**（テーマ・コントラスト別の同梱対応表）/ **approx**（固定近似）/ **none**（取得経路なし）。

### 証拠レベル（監査条件: 4 段階を区別する）

各経路の確度を次の 4 段階で明示する。**L4（実機取得成功）が無い値を確定値として扱わない**。

| レベル | 意味 | 本設計での扱い |
| --- | --- | --- |
| **L1 SDK 宣言** | Adobe SDK ヘッダに API/型/enum が宣言されている | 仕様の根拠。実機未検証の値として approx/table を併記 |
| **L2 Adobe サンプル実績** | SDK サンプル・公式プラグインコードでの使用実績がある | 呼出方法の信頼性が高い。戻り値の意味は L4 待ち |
| **L3 対象 PF 可用性** | aepic の対象形態（AEGP ドッキングパネル、macOS arm64、AE 25+/26/27）で利用可能と判断できる根拠がある | 実装対象とする。旧 AE での不在はフォールバックで吸収 |
| **L4 実機取得成功** | 認定済み実機で値を取得し、期待どおりの値が返ることを確認済み | **現在ゼロ件**。認定後に verification-plan.md の手順で取得 |

現状の経路評価:

| 経路 | L1 | L2 | L3 | L4 |
| --- | --- | --- | --- | --- |
| `PF AE App Suite`（`PF_AppGetBgColor`/`PF_AppGetColor`/`PF_GetFontStyleSheet`） | ✓ `AE_EffectSuites.h:350-604` | ✓ **Panelator**（公式 AEGP パネルサンプル）が `kPFAppSuite, kPFAppSuiteVersion4` で acquire し `PANEL_BACKGROUND`/`LIST_BOX_FILL`/`TEXT_ON_LIGHTER_BG`/`DARK_CAPTION_*` を自パネル UI に使用（`PanelatorUI.cpp:29`、`PanelatorUI_Plat.cpp:63-113`）。`Util/AEGP_SuiteHandler.h:570-572` が v4/5/6 の acquire/release を実装。`UI/ColorGrid` が `PF_App_Color` を `kMaxShortColor 65535` で 0–1 float に正規化（`ColorGrid_UI_Handler.cpp:22-26`） | ✓（AEGP パネルは `SPBasicSuite::AcquireSuite` で取得可。aepic の `Ae` は entry で受け取る `spbasic` を保持済み、`ae.rs:68-127`） | 未 |
| script `app.getAppTheme()`/`getAllowedAppThemes()`/`getUseReducedContrast()` | ✓（AE Engineering 回答・UXP docs） | ✓（Adobe 公式回答） | △ min version 未確定（25.0 説 vs UXP 表記 27.0）→ feature detection 前提 | 未 |
| DVAColorThemesV6.xml table | ✓（S1 として抽出済み） | — | ✓（同梱リソース由来、再配布はしない） | n/a（table 自体が正本） |
| approx 固定値 | — | — | ✓ | n/a |

**含意**: 全てのネイティブ/script 値は L1–L3。「native が返す色が Spectrum と一致するか」「`LABEL_*` がユーザー値を返すか」は L4 未取得のため、設計は「native 優先 + table/approx への降格が常に可能」な構造を必須とする。

### 1.1 色トークン

| トークン群 | 代表値 | 取得経路 | SDK/出典 | 型・値域・単位 | 呼出時点 | 失敗時 |
| --- | --- | --- | --- | --- | --- | --- |
| パネル背景 | `PF_App_Color_PANEL_BACKGROUND`（enum 値 1000） | **native** `PF_AppGetColor` | suite 名 `kPFAppSuite = "PF AE App Suite"`。version 定数は `kPFAppSuiteVersion4=6`（AE 10.0 凍結）/`v5=7`（AE 12.0）/`v6=1`（AE 13.1）（`AE_EffectSuites.h:351-352`、`AE_EffectSuitesOld.h:141,203`）。**推奨は v4（version 6）の acquire**：必要な全関数（GetBgColor/GetColor/GetFontStyleSheet）を含み、Panelator が実使用する唯一の実績ある版。v5 は `PF_AppGetLanguage` 追加、v6 は進捗ダイアログ追加のみで本用途に不要。AEGP からは `SPBasicSuite::AcquireSuite(nameZ, versionL, &suiteP)`（`AEGP_SuiteHandler.h:281`）。aepic の `Ae` は `spbasic` を保持済み（`ae.rs:126-141`）だが private のため `Ae::acquire_suite` 追加が必要（Issue A0） | `PF_App_Color` = `A_u_short`(u16)×3（`AE_EffectSuites.h:476-481`）、**0–65535**。`UI/ColorGrid` が `1.0f/65535` で 0–1 float に正規化する実例あり（`ColorGrid_UI_Handler.cpp:22-26`） | パネル生成時・表示再開時・低頻度ポーリング | table → approx |
| アプリ背景 | `PF_AppGetBgColor` | **native** 同上 | 同上（`AE_EffectSuites.h:521`） | 同上 | 同上 | table → approx |
| 本文/枠/ボタン/状態色 | `PF_App_Color_{FRAME,FILL,TEXT,BUTTON_*,_DISABLED,TEXT_ON_LIGHTER_BG,LIST_BOX_FILL,DARK_CAPTION_*}` | **native** `PF_AppGetColor`（enum `PF_App_Color_NONE=-1`〜`PF_App_Color_NUMTYPES`、`AE_EffectSuites.h:354-463`。Panelator が `PANEL_BACKGROUND`/`LIST_BOX_FILL`/`TEXT_ON_LIGHTER_BG`/`DARK_CAPTION_FILL`/`DARK_CAPTION_TEXT` を使用する実績あり: `PanelatorUI_Plat.cpp:83-113`） | 同上 | 同上 | 同上 | 未対応 enum は個別 fallback |
| **ラベル色（実ユーザー値）** | `PF_App_Color_LABEL_0..16`（enum 428-444） | **native** `PF_AppGetColor` | 同上 | 同上 | 同上 | table（AE 既定 16 色、コミュニティ検証値）→ approx |
| タイムライン系 | `PF_App_Color_TLW_*` | **native** 同上 | 同上 | 同上 | 同上 | table |
| Spectrum 固有トークン（選択ティント・フォーカスリング・semantic 色等） | `ALIAS_HIGHLIGHT_*`, `STATUSLIGHT_*`, `TABS_FOCUS_RING` | **table**（native API に対応 enum なし） | `DVAColorThemesV6.xml`（ae-reference.md） | hex | テーマ名確定後に table 選択 | approx（Dark/Darkest の中間値） |
| テーマ名 | `"light"`/`"dark"`/`"darkest"` | **script** `app.getAppTheme()` | Adobe AE Engineering 回答（AE 25.0 で scripting 追加、community.adobe.com Q529）。UXP 公式 docs は min 27.0 | string | 初回・設定変更検知時のみ（後述） | `app.themeColor` は AE 2026 で削除済み（throw）。AE <25 は API なし → table の既定テーマ or approx |
| 利用可能テーマ一覧 | `getAllowedAppThemes()` | **script** | 同上 | string[] | 初回 | 空配列扱い |
| 高コントラスト | `app.getUseReducedContrast()` | **script** | 同上 | boolean | 初回・変更検知時 | false 扱い |
| コントラスト（旧 API） | `app.themeColor(r,g,b)` | **script（旧）** | AE 2026 で削除・常に throw（UXP docs） | — | — | 使用しない |

### 1.2 タイポグラフィ

| トークン | 取得経路 | SDK/出典 | 型・値域 | 呼出時点 | 失敗時 |
| --- | --- | --- | --- | --- | --- |
| フォント名・サイズ・スタイル | **native** `PF_GetFontStyleSheet(sheet, font_nameP0, font_numPS0, sizePS0, stylePS0)`（`AE_EffectSuites.h:532-537`。PFAppSuite4 にも存在、`AE_EffectSuitesOld.h:154-159`） | sheet は `PF_FontStyleSheet` enum：`SYS/SMALL/SMALL_BOLD/SMALL_ITALIC/MED/MED_BOLD/APP/APP_BOLD/APP_ITALIC`（`AE_EffectSuites.h:492-504`）。戻り値 `PF_FontName` = `A_char[256]`（同:507-512）、`size`/`style` は `A_short*` で **NULL 可**（P0 接尾辞）。`font_numPS0` の単位・style のビット意味はヘッダに記述なし → L4 未確認 | char* + i16（size の単位は pt かどうか未確認） | パネル生成時・再取得時 | システムフォールバック（CPUI 既定） |
| フォントサイズ（UI 全体） | **native（部分）** — `PF_GetFontStyleSheet` の `size` が UI フォントサイズを反映するかは**未確認**。AE の UI スケール専用 API はヘッダ内に見つからず | — | — | — | approx（13px）+ text_scale 機構 |
| フォントの CPUI 適用 | **blocked（CPUI 境界）** — `ui.text().font(FontKind::Custom)` は存在するが（`ui/text.rs:377`）、透過 Offscreen に `FontSet` を渡す公開 API が cpui 0.1.4 に無い。`Offscreen::with_fonts` は `#[doc(hidden)]` で背景が不透明固定（`offscreen.rs:170-184`）、`set_transparent` は pub(crate)、`new_transparent` に fonts 版が無い → **AE フォント名を取得できてもパネルへ適用できない**。upstream への公開 API 追加が必要（Issue H） | — | — | — | プラットフォームフォント（macOS は SF 系）で確定。フォント名は `ThemeSnapshot` に記録のみ |
| 行高・letter-spacing | **none** | SDK に該当 API なし。CPUI にも letter-spacing 機構なし（`cpui-0.1.4/src` 全体に該当フィールド無し） | — | — | approx（Spectrum 値） |

### 1.3 寸法・その他

| トークン | 取得経路 | 備考 | 失敗時 |
| --- | --- | --- | --- |
| UI スケール（AE 側設定） | **none（未確認）**。ヘッダに専用 API なし。`htUIScale` はバイナリ文字列のみ | AE の UI 倍率設定がドッキングパネルのポイントサイズに効くか自体が未検証 | backing scale（`CpuiHost.scale`、NSWindow backingScaleFactor 由来）と混同しない。AE UI スケールは approx/未対応として記録 |
| 行高・パディング・アイコン寸法 | **none** | SDK にレイアウト定数 API なし | Spectrum/DVA table → approx |
| パネル表示状態 | **native** `AEGP_IsShown`（`AEGP_PanelSuite1`、aepic-core `ae.rs:297` に実装済み） | 表示/非表示のポーリング用。通知 API ではない | — |
| スクロールバー・ツールチップ | **none** | CPUI 側の問題（design-spec §5） | CPUI 既定 |

### 1.4 取得可否のまとめ

- **直接値で取れる**: パネル/アプリ背景、約 100 の UI 色（ラベル実色含む）、フォント名/サイズ/スタイル、テーマ名（script）、高コントラスト（script）。
- **テーマ名→RGB の対応表が必要**: Spectrum 固有トークン（選択/フォーカス/semantic/UI 部品色の多く）。native API が返すのはレガシー色セットであり、Spectrum の全トークンを網羅しない。
- **取得できない**: AE UI スケール専用値、行高・余白・アイコン寸法の直接値 → Spectrum/DVA table と固定近似。
- **重要な留保**: `PF_AppGetColor` が Spectrum テーマ（light/dark/darkest）に追従して値を返すか、レガシーカラースキームのままかは**未検証**（実機認定後に確認）。`PF_App_Color_LABEL_*` がユーザーのカスタムラベル色を返すかも未検証 — 返せば「ラベル番号から色を推定しない」要件を満たす最良経路。

## 2. 解決と更新の設計

### 2.1 解決優先順位（トークンごと）

```
1. ユーザー明示上書き（生成アプリ側が Theme をカスタマイズした場合）  … 最優先
2. native 取得値（PFAppSuite: 色・フォント）                          … ホスト現在値
3. script 取得値（テーマ名・コントラスト → table 選択）               … ホスト現在値
4. テーマ×コントラスト別対応表（DVAColorThemesV6.xml 由来、同梱）       … 準ホスト値
5. 明示した固定代替値（design-spec の approx 値）                       … 最終 fallback
```

- 「同じ意味の有効なホスト値を優先」：native 値が取れれば table より優先。native が返す色が Spectrum と一致しない場合（レガシー値の可能性）は、**テーマ名で table を選ぶべきか native 値を使うべきかをトークン群ごとに定義**する。初期方針: 背景・本文・ラベル・フォントは native 優先（実測値）、選択/フォーカス/semantic は table 優先（Spectrum 固有で native に対応なし）。native 値と table 値が矛盾した場合の検証は実機計測（Issue G）で行う。
- **ラベル色**: `PF_App_Color_LABEL_*` が取得できれば実ユーザー値をそのまま使う（番号→色の推定をしない）。取得不可時のみ AE 既定 16 色 table → approx。

### 2.2 更新契機

| 契機 | 処理 | コスト・実装上の根拠 |
| --- | --- | --- |
| パネル生成（初回） | 全トークン解決: native 色/フォント一括 + script テーマ名 + table 選択 | native ~100 回の `PF_AppGetColor`（C 呼出、軽い）+ script 1 回。呼出位置は `PanelApp::new`（AE メインスレッド、`plugin_macro.rs` の create_panel_hook 内） |
| 表示中ポーリング | `App::ui` の既存 `maybe_refresh`（`ui.rs:153-158`、`POLL_INTERVAL=400ms`）に相乗りし、間引いた cadence（例: 2–5 秒ごとに 1 回）で `PF_AppGetColor` の主要色（背景・テキスト・パネル背景の 3–5 色）を再取得。差分があれば全体再解決 | フレーム駆動の `ui.request_repaint_after(POLL_INTERVAL)`（`ui.rs:376`）が既に 400ms 周期で frame を起こすため、AEGP idle hook の追加登録は不要。native 呼出のみ、script なし |
| 表示再開 | `AEGP_IsShown`（`context().panel_visibility`、`ae.rs` 実装済み）で false→true を検出したら全トークン再解決。script は再実行しない（テーマ名は前回値を使用、または長周期で再確認） | IsShown は `AeContext` 経由の dispatch でメインスレッド実行。追加コストは dispatch 1 件/ポーリング |
| script 再取得 | テーマ名・コントラストは script 実行が重いため、初回 + 明示的 refresh + 長周期（例: 30 秒 or 表示再開時）に限定 | `AEGP_ExecuteScript` 1 回/回（`script.rs:60-117`）。`scripting_available()` で事前確認 |
| 手動 refresh | 開発者向け invoker（`refresh_theme`）を生成物に用意 | 任意 |

**禁止事項（監査条件）**: 描画ごとのスクリプト実行・設定書込みは行わない。script は上記契機のみに限定。AEGP idle hook（`dispatch_idle_hook`）は dispatch キュー専用であり、テーマポーリングをそこに載せると dispatch 済みジョブと競合するため、**テーマポーリングは frame ループ（`App::ui` → `maybe_refresh`）側に置く**のが正しい境界。

### 2.3 キャッシュと失効

- `ThemeSnapshot`（解決済みトークン一式）をパネル状態に保持。native 値は取得のたびに新しい `PF_App_Color` が返るため「キャッシュ」は「前回値との差分検出」に使う。
- 失効条件: suite の `ReleaseSuite`（プラグイン終了時）、script エンジン利用不可（`scripting_available()` false → script 経路をスキップし table/approx へ）、`PF_Err` 非 0 → 該当トークンを fallback に降格。
- 部分失敗: 色は取れるが script が失敗 → native 色 + 既定テーマ table。script は取れるが native suite が無い（旧 AE）→ script テーマ名 + table + approx。

### 2.4 描画への反映

- `CpuiHost` の `Theme` を `ThemeSnapshot` から再構築する。`Context::set_theme(Theme)` が公開 API（`context/settings.rs:36-41`）で、`resolve_theme` が `settle=true` を立てて再描画を予約する（同:278-306）ため、テーマ差替は `CpuiHost::frame` 内で `ctx.set_theme` を呼ぶだけで次フレームに反映される。`Offscreen` ターゲットの再生成は不要。
- **テーマの受け渡し経路（実装の確定形）**: `App::ui` のシグネチャは `fn ui(&mut self, ui: &mut Ui<'_>)` で `Context`/`Window` を受け取らないため、アプリ側から `ctx.set_theme` を直接呼べない。そこで `CpuiHost` が `Fn(&A) -> Theme` の theme source を保持し、`frame()` の先頭で `source(&self.app)` を評価・差分があれば `ctx.set_theme` する（design-spec §8.2）。生成アプリの `PanelApp` は `HostSettings` を所有し、`host_theme()` で現在の `Theme` を返す。
- **透明合成背景**: `panel_view.rs` の NSView background を `ThemeSnapshot.background` に連動（P0 の二重管理を SoT 化で解消）。`PanelBackend` に `theme_background()` を追加し、`install_panel` の初期設定と frame 後の差分検出で layer 色を更新する。
- **文字・フォント**: `PF_GetFontStyleSheet` でフォント名は取得できるが、**cpui 0.1.4 の公開 API では透過 Offscreen に `FontSet` を渡せない**（§1.2「フォントの CPUI 適用」）。したがって AE フォント名は `ThemeSnapshot.font_family` に記録するのみで、実際の描画はプラットフォームフォントにフォールバックする。upstream で透過+フォント指定の公開 API が追加された時点で有効化する二段階とする（Issue H）。
- **再レイアウト・当たり判定**: テーマ変更でフォントサイズが変わる場合のみ再レイアウトが必要。色のみの変更は再レイアウト不要（rects は論理座標で不変）。`widget_rects` プロトコルで検証可能。

### 2.5 ライフサイクル仕様（取得・更新・失効・再描画・終了）

`HostSettings` の状態機械を確定する。実装はこの状態遷移に従う。

```
            ┌──────────┐  suite+script  ┌───────────┐  差分検出   ┌──────────┐
            │ Uninit   │───────────────▶│ Resolving │───────────▶│ Resolved │
            └──────────┘                └───────────┘            └──────────┘
                 │                            │  部分失敗              │ 変更契機
                 │ suite 失敗                 ▼                      ▼
                 ▼                     ┌───────────┐          ┌───────────┐
            ┌──────────┐               │ Degraded  │◀─────────│ Stale     │
            │ Degraded │               │ (table/   │  ポーリング│(前回値で │
            │ (approx  │               │  approx)  │  差分なし │ 描画継続) │
            │  のみ)   │               └───────────┘          └───────────┘
            └──────────┘
                                    終了時: すべての状態で ReleaseSuite → script 解放 → 状態破棄
```

| 状態 | 意味 | 描画に使う値 | 遷移契機 |
| --- | --- | --- | --- |
| `Uninit` | 生成直後、未取得 | なし（初回 frame 前に必ず解決する） | `resolve()` 呼出 |
| `Resolving` | 取得中（native + script） | なし（ブロッキング。AE メインスレッド上で実行するため UI は数 ms 止まるのみ） | 取得完了/失敗 |
| `Resolved` | 全経路成功 | `ThemeSnapshot`（native 優先値 + table 補完） | 差分検出・契機で `Stale` へ |
| `Stale` | 前回値を保持したまま再解決待ち | 前回 `ThemeSnapshot`（**古い値で描き続ける**。テーマ変更の瞬間に空白/ちらつきを出さない） | 再解決完了で `Resolved`/`Degraded` |
| `Degraded` | 一部または全部の経路が失敗 | 失敗トークンのみ降格（native 失敗→table、script 失敗→既定テーマ、全失敗→approx） | 回復契機（ポーリング差分・手動 refresh）で `Resolved` へ復帰可 |

**不変条件**

1. `ThemeSnapshot` は常に完全（全トークンに値がある）。部分的に「未解決」のトークンを UI に渡さない — 解決時に fallback まで降りて確定させる。
2. 描画は `Resolved`/`Stale`/`Degraded` のいずれでも常に直前の完全な `ThemeSnapshot` を使う。`Resolving` 中に frame が来た場合は前回値で描画する（`Stale` と同じ扱い）。
3. `Uninit` から `Resolved`/`Degraded` への遷移は**最初の frame より前**に完了させる。実装位置は生成アプリの `PanelApp::new`（`plugin_macro.rs` が `CpuiHost::new` に渡す前に `<$app>::new(refcon)` が走る、AE メインスレッド上の同期解決）。

**失効・破棄**

- プラグイン終了（AE のアンロード、`AEGP_Dispose`）: suite `ReleaseSuite`、script 参照解放、`ThemeSnapshot` 破棄。**終了後のポーリング・再解決は行わない**。
- **suite の所有者は `Ae` に一本化する**: `Ae` は entry で `spbasic` を保持し（`ae.rs:126-141`）、既存 `Drop` が 12 suite を `ReleaseSuite` する（`ae.rs:336-360`）。`PF AE App Suite` の acquire 結果も同じ `Ae` が保持し、同じ `Drop` で解放する。`HostSettings` は `&Ae` を借りて解決するだけで suite handle を所有しない — これにより「誰が acquire し誰が release するか」の一意性を保ち、`HostSettings` が app より長生きする経路（無いが）でも二重解放にならない。script 側に保持物は無い（`execute_script` は呼出ごとに完結、`script.rs:60-117`）。
- suite が途中で無効化された場合（AE のバージョン差で `AcquireSuite` が後から失敗）: 次回ポーリングで検出し `Degraded` へ降格。既に取得済みの `PF_App_Color` 値はコピー済みなので安全。
- script エンジンが利用不可（`scripting_available()` false、ExtendScript 無効化設定）: script 経路のみ無効化し `Degraded`（native 色 + 既定テーマ table）。パネル全体は動作継続。

**再描画・再レイアウトの規則**

| 変更種別 | 再描画 | 再レイアウト | 当たり判定 |
| --- | --- | --- | --- |
| 色のみ（背景・文字・状態色） | 必要（全 dirty） | 不要 | 不変（rects は論理座標） |
| フォントサイズ変更 | 必要 | **必要**（行高・テキスト extents が変わる） | `widget_rects` で再計算・検証 |
| フォントファミリのみ | 必要 | 条件付き（metrics が変わる場合） | 同上 |
| 行高・余白トークン変更 | 必要 | 必要 | 同上 |

- 再レイアウトは「フォントサイズ or 寸法トークンが前回値と異なる場合のみ」。比較は `ThemeSnapshot` の該当フィールドで行い、無変更ならレイアウトパスをスキップする（無駄な再計算を避ける）。
- AE メインスレッド上での再解決は同期的に行い、完了後に 1 フレーム dirty を立てる。ポーリング間隔内の中間状態は作らない（解決は atomic に `ThemeSnapshot` を差し替える）。

### 2.6 解決済みトークン対応表（全トークン）

Proof 要求の「全トークンの取得元・適用条件・型・単位・保証範囲・優先順位・代替値」を一表に集約する。優先順位は §2.1 の 1–5（ユーザー上書き > native > script→table > table > approx）。

**番号の読み方**: ①=ユーザー上書き、②=native、③=script 経由の table 選択（テーマ名・コントラストで table の行/列を選ぶ）、④=table/derived（script 非依存の Spectrum 定数、または table 値からの合成）、⑤=approx 固定値。色トークンでは ③と④の境界は「script のテーマ名が選択に必須かどうか」で、テーマ依存の table 参照は ③、テーマ非依存の Spectrum 定数は ④ とする。

#### 色トークン

| design token | 解決ソース（優先順位順） | 型・単位 | 適用条件 | 保証範囲 | 代替値（最終 fallback） |
| --- | --- | --- | --- | --- | --- |
| `background` | ①user ②`PF_AppGetColor(PANEL_BACKGROUND)` ③table `PANEL_BACKGROUND_COLOR` | `Rgba`/hex | 常時 | native がホスト現在値を返す（L1–L3、L4 未） | dark `#333333` / darkest `#1f1f1f` / light `#f0f0f0` 系 |
| `app_background`（窓地） | ②`PF_AppGetBgColor` ③table | 同上 | 常時 | 同上 | `background` と同値 |
| `foreground` | ②`PF_AppGetColor(TEXT系)` ③table `BODY_TEXT_COLOR` | 同上 | 常時 | 同上 | テーマ別 `BODY_TEXT_COLOR` |
| `muted_foreground` | ②`BUTTON_SECONDARY_TEXT_COLOR`/placeholder 系 ③table `TABLE_HEADER_TEXT_COLOR`/`TEXTFIELD_PLACEHOLDER` | 同上 | 常時 | **部分保証**: 対応 enum が無いテーマ差は table 依存 | テーマ別値 |
| `surface`（浮き面） | ③table `CARD/POPOVER_BACKGROUND_COLOR`（native に直接対応なし） | hex | 常時 | table のみ（L1–L3） | dark `#262626` / darkest `#2e2e2e` |
| `muted`（ホバー面） | ③derived: `ALIAS_HIGHLIGHT_HOVER`（白 7–8%）を背景に合成 ⑤approx | `Rgba`（alpha 合成） | 常時 | derived の合成は設計値。native 対応 enum なし | 白 8% 合成 |
| `border` / `border_strong` | ②`TEXTFIELD_BORDER_COLOR`/`TABS_RULE_COLOR` ③table | hex | 常時 | border_strong は TEXTFIELD_BORDER が近似 | テーマ別値 |
| `accent` | ②`BUTTON_CTA_BACKGROUND_COLOR` 相当 or `LINK_TEXT_COLOR` ③table `BUTTON_CTA_BACKGROUND_COLOR`/`TABS_FOCUS_RING_COLOR` | hex | 常時 | native に「アクセント」単一 enum は無く役割対応で選択 | `#1573e6`（dark/darkest 共通） |
| `accent_hover`/`accent_active`/`ring`/`selection` | ③derived: accent から `with_accent` 相当の導出 + table `ALIAS_HIGHLIGHT_*` の alpha | `Rgba` | 常時 | **derived**: alpha 値は Spectrum 定義（L1） | accent `#1573e6` + alpha 0.15–0.30 |
| `selected_hover` | ③derived: `ALIAS_HIGHLIGHT_SELECTED_HOVER`（青 25–30%） | `Rgba` | 選択行の hover 時 | table のみ | accent @0.30 |
| `secondary`/`secondary_foreground` | ②`BUTTON_PRIMARY_TEXT_COLOR`/`BUTTON_SECONDARY_TEXT_COLOR` ③table | hex | 常時 | ghost ボタン文字・地 | テーマ別値 |
| `danger`/`warning`/`success`/`info` | ③table `STATUSLIGHT_*_DOT_COLOR`（native 対応 enum なし） | hex | semantic 表示時 | table のみ | dark/darkest 値（design-spec §1.1） |
| `tooltip`/`tooltip_foreground` | ④table `TOOLTIP_*`（テーマ非依存）②CPUI `theme.tooltip` | hex | tooltip 表示時 | table + CPUI 既定 | `#737373`/`#ffffff` |
| `label_chip[i]`（i=0..16） | ②`PF_AppGetColor(LABEL_i)` ④AE 既定 16 色 table（テーマ非依存）⑤approx | hex | ラベル表示時 | **native がユーザー値を返すか L4 未**。返さない場合 table | AE 既定 16 色（ae-reference.md） |
| `scrollbar` | ⑤CPUI 既定（色公開の有無は未確認） | — | スクロール時 | **保証なし**（CPUI 依存） | CPUI 既定 |

#### タイポグラフィ・寸法トークン

| design token | 解決ソース | 型・単位 | 適用条件 | 保証範囲 | 代替値 |
| --- | --- | --- | --- | --- | --- |
| `font_family` | ②`PF_GetFontStyleSheet(APP)` の fontName を `ThemeSnapshot` に記録。**CPUI 適用は blocked**（透過 Offscreen に FontSet を渡す公開 API が cpui 0.1.4 に無い、§1.2）→ 実描画は ⑤プラットフォームフォント | 文字列（`A_char[256]`）→ `Font`（将来） | 全テキスト | **記録のみ保証**。upstream API 追加後に `FontKind::Custom` で適用予定。fontdb が AE 同梱フォントを解決できるかは未確認 | システムフォント（SF）で確定 |
| `font_size_base`/`font_size_sm`/`font_size_lg` | ②`PF_GetFontStyleSheet` の size が UI スケールを反映するか**未確認**（size の単位も未確認） → 反映するなら採用 ⑤固定値 | px（論理） | 全テキスト | **未保証**（L4 待ち）。size が UI スケール非対応なら固定値 | 13 / 11 / 15 px（暫定）。`Theme.font_size*` フィールドで CPUI 側へ反映可能（`theme.rs:84-92`） |
| `line_height`/`letter_spacing` | ⑤approx（Spectrum 値） | px / em | 全テキスト | **保証なし**。SDK に API なし、CPUI に letter-spacing 機構なし（`TextSpec` に該当フィールド無し） | Spectrum `line-height 1.5` |
| `control_height_*` | ⑤approx（Spectrum `*_HEIGHT`=32px） | px | ボタン/入力/選択 | table のみ（native 対応なし） | 24/32/40 |
| `row_height` | ⑤approx（暫定 24px） | px | リスト行 | **暫定**。実機計測待ち | 24px |
| `radius_*` | ⑤approx（Spectrum `BORDER_RADIUS`） | px | 全コンポーネント | table のみ | 2/4/4 |
| `spacing`/`padding` | ⑤approx（4/8/12 リズム） | px | 全コンポーネント | 設計値 | 4/8/12 |
| `ui_scale`（AE 側） | ②`PF_GetFontStyleSheet` size からの推定を試行 → なしは **none** | 倍率 | 全体 | **未保証**。AE UI スケール専用 API はヘッダに無し | backing scale（`CpuiHost.scale`）のみ対応 |

#### 解決の適用条件（いつ・どの経路を使うか）

- **常時**: 色・フォント・寸法の全トークン。パネル表示中は常に解決済み `ThemeSnapshot` が存在する。
- **semantic 色**（danger/warning/success）: 対応コンポーネントが使う時のみ参照。未使用なら解決をスキップしてよい（コスト削減）が、`ThemeSnapshot` には常に値を持たせる（§2.5 不変条件 1）。
- **label_chip**: ラベルを表示するコンポーネントのみ。`LABEL_*` の native 取得は 17 回の `PF_AppGetColor` で済むため常時取得でよい。
- **script 経路**: 初回 + 長周期 + 手動 refresh のみ（§2.2）。描画・ポーリングごとには呼ばない。

## 3. 反証条件（設計の検証計画）

各ケースで「入力 → 採用値と出所 → 描画期待値」を定義。モック・局所試験・認定後のホスト実測を分離する。

| # | ケース | 入力 | 期待される解決 | 描画期待値 | 検証方法 |
| --- | --- | --- | --- | --- | --- |
| C1 | 異なるテーマ（dark vs darkest） | `getAppTheme()` = "dark" / "darkest" | native 色 + 対応 table | 背景・選択色がテーマごとに異なる。同一固定背景で通さない | mock（table 選択ロジックの単体試験）+ 実機（認定後） |
| C2 | 同一テーマのコントラスト差 | `getUseReducedContrast()` = true/false | コントラスト別 table（border/文字の強調差） | reduced 時は border_strong・muted_foreground がより明確 | mock + 実機 |
| C3 | 部分取得（native のみ成功） | PFAppSuite 取得可、script 失敗/無効 | native 色を使用 + 既定テーマ table | 色はホスト値、テーマ依存トークンは既定 table | mock（script 失敗を注入） |
| C4 | 部分取得（script のみ成功） | PFAppSuite 失敗、script 成功 | script テーマ名 → table + approx 色 | 全トークンが table/approx で一貫 | mock |
| C5 | 未知テーマ名 | `getAppTheme()` = "sepia" 等の未知値 | getAllowedAppThemes に含まれない → 既定テーマ扱い + 警告ログ | table の既定（dark 相当）を使用 | mock |
| C6 | 全取得失敗 | suite 失敗 + script 失敗 | 全 approx（design-spec §1.1 の固定値） | 現行の「固定テーマ」表示に退化、クラッシュしない | mock |
| C7 | 表示中のテーマ変更 | パネル表示中に AE テーマを変更 | ポーリングで native 色差分を検出 → 再解決 → 再描画 | 次フレームで新色が反映。ちらつきなし | mock（差分検出）+ 実機 |
| C8 | 非表示中の変更→再表示 | 非表示中に変更、IsShown で検出 | 表示再開時に全トークン再解決 | 表示時点の最新値 | mock |
| C9 | ラベル色のカスタム | ユーザーがラベル色を変更 | `LABEL_*` が新色を返す（未検証） | チップが実ユーザー色に追従 | **実機必須**（native がユーザー値を返すか未確認） |
| C10 | フォント取得 | `PF_GetFontStyleSheet(APP)` | フォント名/サイズ/スタイルを `ThemeSnapshot` に記録。**CPUI 適用は upstream API 待ちのため描画はプラットフォームフォント** | UI フォントはプラットフォームフォントで描画（AE フォント非適用は既知の境界として記録）。取得値自体は snapshot に残る | 実機（取得値の確認のみ。適用は CPUI upstream 待ち） |
| C11 | backing scale vs UI スケール | Retina 2x + AE UI scale 100%/150% | backing scale は `CpuiHost.scale`、UI スケールは別系統 | 混同しない。UI スケールの影響は未検証として記録 | 実機 |
| C12 | suite バージョン不一致（旧 AE） | `AcquireSuite("PF AE App Suite", 6)`（v4）が失敗（AE < 10.0 相当） | native 色経路をスキップ → script/table/approx へ降格 | パネルは動作継続、`Degraded` 状態 | mock（suite 失敗注入） |
| C13 | script が例外/非文字列を返す | `getAppTheme()` が throw、または `"dark"` 以外の型を返す | 戻り値を検証し、不正値は未知テーマ扱い（C5 と同じ）→ 既定テーマ + 警告ログ | クラッシュしない、table の既定を使用 | mock |
| C14 | 高速連続テーマ切替 | 表示中に dark→darkest→light を短時間に切替 | ポーリングは間引かれ、各遷移で atomic に `ThemeSnapshot` を差し替え。中間フレームの混在色なし | 最終状態が正しく、途中で色が混ざらない | mock（差分検出の単体試験）+ 実機 |
| C15 | ラベルカスタム + 高コントラスト併用 | ユーザーがラベル色変更 + reduced contrast ON | `LABEL_*` の native 値（L4 次第）+ コントラスト別 table。ラベル色はコントラストで変わらない前提を検証 | チップ色はユーザー値、文字コントラストは 4.5:1 維持 | 実機 |
| C16 | フォント取得失敗・未登録 | `PF_GetFontStyleSheet` が空/失敗、または戻り値が非 UTF-8/空文字 | フォント名を検証し、失敗時は `font_family` を未設定のまま `ThemeSnapshot` に記録（描画は常にプラットフォームフォント）。クラッシュしない | クラッシュしない、プラットフォームフォントで描画 | mock（font 名空・非 UTF-8 を注入） |
| C17 | プラグイン再読込 | AE でパネルを閉じて再度開く（同一プロセス内 reload） | `Uninit`→`Resolving`→`Resolved` を再実行。前回の suite/script 参照は解放済み | 新しい `ThemeSnapshot` で描画、リソースリークなし | mock + 実機 |
| C18 | 非表示中の長時間経過 | パネル非表示のまま AE テーマを変更→1 時間後に表示 | `AEGP_IsShown` false→true で全トークン再解決（script は長周期でも可） | 表示時点の最新値、古い色の残留なし | mock |

## 4. 既存資料との整合（差分）

| 資料 | 変更点 |
| --- | --- |
| `design-spec.md` §1.1 | 「Darkest 系を既定」→「ホスト解決優先 + テーマ×コントラスト table + approx fallback」の動的解決に書き換え。色値表は「dark 基準の参考値」として位置づけ変更 |
| `design-spec.md` §7 | 「既定テーマを Darkest で確定」→「テーマ名を script で取得し table 選択。Darkest 固定は撤回」 |
| `comparison.md` | 判定表の「地色 `#1f1f1f`」を「ホスト解決値（native PANEL_BACKGROUND）」に修正。退行リスクの muted_foreground 記述をテーマ依存に修正 |
| `issues.md` | Issue A0（aepic-sys/aepic-core の取得プリミティブ + 解決ロジック）と Issue A（aepic-panel の公開 API + 動的テーマ基盤）に分解。Darkest 固定の受入条件を撤回 |
| `ae-reference.md` | 変更なし（参照資料として維持）。テーマ一覧に「script が返すのは light/dark/darkest の 3 値、DVA の 6 テーマは内部定義の可能性」を追記 |
| `assets/*.svg` | モックは「dark 基準の illustrative」と注記。実際の色はホスト解決に依存 |

## 5. 未検証事項と実機検証計画

以下は **L4（実機取得成功）が無い項目**であり、確定値として扱わない。確認手順・前提条件・期待値・影響範囲は [verification-plan.md](verification-plan.md) に集約した。実機でしか確定できない事実と、モック/単体試験で先に確定できる動作仕様を分離している。

1. `PF_AppGetColor` が Spectrum テーマに追従するか、レガシー値を返すか。
2. `PF_App_Color_LABEL_*` がユーザーカスタムラベル色を返すか。
3. `PF_GetFontStyleSheet` の size が UI スケールを反映するか。
4. `app.getAppTheme()` の ExtendScript での正確な min version（25.0 説 vs UXP 27.0 表記）。
5. AE UI スケール設定がドッキングパネルのポイントサイズ・フォントに効くか。
6. テーマ変更時に native 色が即時更新されるか、再取得が必要か。
7. 高コントラスト（reduced contrast）時の PF 色の変化。
8. `PF_AppGetColor` が返す色と DVAColorThemesV6.xml の対応関係（native 値と table 値が矛盾した場合の優先順位の最終決定に必要）。
9. `PF_GetFontStyleSheet` の `size`/`style`/`font_numPS0` の単位と意味（ヘッダに記述なし。size が pt かどうか、style のビット構成）。
10. `PF_FontName`（`A_char[256]`）のエンコーディング（ASCII 前提か UTF-8 か。日本語フォント名の扱い）。
11. CPUI upstream: 透過 Offscreen + カスタム `FontSet` の公開 API（`new_transparent_with_fonts` 相当）が追加されるか、追加された場合に `FontSpec::Name` が AE 同梱フォントを fontdb 経由で解決できるか。
