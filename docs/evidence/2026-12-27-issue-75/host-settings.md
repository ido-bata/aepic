# #75 ホスト設定の取得・解決・追従設計

再監査指摘への対応。**Darkest 固定を撤回**し、AE ホストの現在値を第一の情報源とする動的デザイントークン基盤を設計する。既存の Spectrum/DVA 調査（[ae-reference.md](ae-reference.md)）はフォールバック表と部品寸法の参照資料として維持する。

## 1. 取得経路の棚卸し

対象: aepic が生成する AEGP ドッキングパネルプラグイン（PF 効果プラグインではない）。比較基準 AE: 2027（ローカル）/ SDK ヘッダは `Examples/Headers`（AE_GeneralPlug.h v26.x 系、kAEGPCompSuiteVersion13=27 等から AE 26.3+ 時点のものと推定）。

凡例: 取得方法 = **native**（C suite 直叩き）/ **script**（ExtendScript 経由）/ **derived**（取得値からの導出）/ **table**（テーマ・コントラスト別の同梱対応表）/ **approx**（固定近似）/ **none**（取得経路なし）。

### 1.1 色トークン

| トークン群 | 代表値 | 取得経路 | SDK/出典 | 型・値域・単位 | 呼出時点 | 失敗時 |
| --- | --- | --- | --- | --- | --- | --- |
| パネル背景 | `PANEL_BACKGROUND` | **native** `PF_AppGetColor(PF_App_Color_PANEL_BACKGROUND)` | `kPFAppSuite` v6 (`"PF AE App Suite"`, version 1)。AEGP から `SPBasicSuite::AcquireSuite` で取得可（`Util/AEGP_SuiteHandler.h:572` が AEGP 側で v4/5/6 を acquire する実例） | `PF_App_Color` = u16×3、**0–65535**（`ColorGrid_UI_Handler.cpp` の `kMaxShortColor 65535` で確認） | パネル生成時・表示再開時・低頻度ポーリング | table → approx |
| アプリ背景 | `PF_AppGetBgColor` | **native** 同上 | 同上 | 同上 | 同上 | table → approx |
| 本文/枠/ボタン/状態色 | `PF_App_Color_{FRAME,FILL,TEXT,BUTTON_*,_DISABLED,TEXT_ON_LIGHTER_BG,LIST_BOX_FILL,DARK_CAPTION_*}` | **native** `PF_AppGetColor`（enum 約 100 値、`AE_EffectSuites.h:355-466`） | 同上 | 同上 | 同上 | 未対応 enum は個別 fallback |
| **ラベル色（実ユーザー値）** | `PF_App_Color_LABEL_0..16` | **native** `PF_AppGetColor` | 同上 | 同上 | 同上 | table（AE 既定 16 色、コミュニティ検証値）→ approx |
| タイムライン系 | `PF_App_Color_TLW_*` | **native** 同上 | 同上 | 同上 | 同上 | table |
| Spectrum 固有トークン（選択ティント・フォーカスリング・semantic 色等） | `ALIAS_HIGHLIGHT_*`, `STATUSLIGHT_*`, `TABS_FOCUS_RING` | **table**（native API に対応 enum なし） | `DVAColorThemesV6.xml`（ae-reference.md） | hex | テーマ名確定後に table 選択 | approx（Dark/Darkest の中間値） |
| テーマ名 | `"light"`/`"dark"`/`"darkest"` | **script** `app.getAppTheme()` | Adobe AE Engineering 回答（AE 25.0 で scripting 追加、community.adobe.com Q529）。UXP 公式 docs は min 27.0 | string | 初回・設定変更検知時のみ（後述） | `app.themeColor` は AE 2026 で削除済み（throw）。AE <25 は API なし → table の既定テーマ or approx |
| 利用可能テーマ一覧 | `getAllowedAppThemes()` | **script** | 同上 | string[] | 初回 | 空配列扱い |
| 高コントラスト | `app.getUseReducedContrast()` | **script** | 同上 | boolean | 初回・変更検知時 | false 扱い |
| コントラスト（旧 API） | `app.themeColor(r,g,b)` | **script（旧）** | AE 2026 で削除・常に throw（UXP docs） | — | — | 使用しない |

### 1.2 タイポグラフィ

| トークン | 取得経路 | SDK/出典 | 型・値域 | 呼出時点 | 失敗時 |
| --- | --- | --- | --- | --- | --- |
| フォント名・サイズ・スタイル | **native** `PF_GetFontStyleSheet(PF_FontStyleSheet)` | `kPFAppSuite` v6。slot: `SYS/SMALL/MED/APP` + `_BOLD/_ITALIC`（`AE_EffectSuites.h:490-505`）。戻り値: `PF_FontName`(255文字), size, style（A_short） | char* + i16 | パネル生成時・再取得時 | システムフォールバック（CPUI 既定） |
| フォントサイズ（UI 全体） | **native（部分）** — `PF_GetFontStyleSheet` の `size` が UI フォントサイズを反映するかは**未確認**。AE の UI スケール専用 API はヘッダ内に見つからず | — | — | — | approx（13px）+ text_scale 機構 |
| 行高・letter-spacing | **none** | SDK に該当 API なし | — | — | approx（Spectrum 値） |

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

| 契機 | 処理 | コスト |
| --- | --- | --- |
| パネル生成（初回） | 全トークン解決: native 色/フォント一括 + script テーマ名 + table 選択 | native ~100 回の `PF_AppGetColor`（C 呼出、軽い）+ script 1 回 |
| パネル表示再開 | `AEGP_IsShown` のポーリングで false→true を検出したら再解決 | IsShown は安い native 呼出。script は再実行しない（テーマ名は前回値を使用、または低頻度で再確認） |
| 定期ポーリング | 表示中のみ、例えば 2–5 秒間隔で `PF_AppGetColor` の主要色（背景・テキスト・パネル背景の 3–5 色）を再取得し、差分があれば全体再解決 | native 呼出のみ、script なし。コストは無視できるレベル |
| script 再取得 | テーマ名・コントラストは script 実行が重いため、初回 + 明示的 refresh + 長周期（例: 30 秒 or 表示再開時）に限定 | `AEGP_ExecuteScript` 1 回/回 |
| 手動 refresh | 開発者向け invoker（`refresh_theme`）を生成物に用意 | 任意 |

**禁止事項（監査条件）**: 描画ごとのスクリプト実行・設定書込みは行わない。script は上記契機のみに限定。

### 2.3 キャッシュと失効

- `ThemeSnapshot`（解決済みトークン一式）をパネル状態に保持。native 値は取得のたびに新しい `PF_App_Color` が返るため「キャッシュ」は「前回値との差分検出」に使う。
- 失効条件: suite の `ReleaseSuite`（プラグイン終了時）、script エンジン利用不可（`scripting_available()` false → script 経路をスキップし table/approx へ）、`PF_Err` 非 0 → 該当トークンを fallback に降格。
- 部分失敗: 色は取れるが script が失敗 → native 色 + 既定テーマ table。script は取れるが native suite が無い（旧 AE）→ script テーマ名 + table + approx。

### 2.4 描画への反映

- `CpuiHost` の `Theme` を `ThemeSnapshot` から再構築し、`resize`/`frame` 時に差分があれば `Offscreen` ターゲットはそのまま（テーマは描画時に参照されるため再生成不要、再描画フラグのみ）。
- **透明合成背景**: `panel_view.rs` の NSView background を `ThemeSnapshot.background` に連動（P0 の二重管理を SoT 化で解消）。
- **文字・アイコン**: フォント名が `PF_GetFontStyleSheet` で取得できた場合、CPUI の `FontStack` に登録を試行（権利・容量は配布側の問題として別 Issue）。取得できなければシステムフォント。
- **再レイアウト・当たり判定**: テーマ変更でフォントサイズが変わる場合のみ再レイアウトが必要。色のみの変更は再レイアウト不要（rects は論理座標で不変）。`widget_rects` プロトコルで検証可能。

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
| C10 | フォント取得 | `PF_GetFontStyleSheet(APP)` | フォント名/サイズ取得 → CPUI 登録試行 | UI フォントが AE と一致 or システムフォールバック | 実機 |
| C11 | backing scale vs UI スケール | Retina 2x + AE UI scale 100%/150% | backing scale は `CpuiHost.scale`、UI スケールは別系統 | 混同しない。UI スケールの影響は未検証として記録 | 実機 |

## 4. 既存資料との整合（差分）

| 資料 | 変更点 |
| --- | --- |
| `design-spec.md` §1.1 | 「Darkest 系を既定」→「ホスト解決優先 + テーマ×コントラスト table + approx fallback」の動的解決に書き換え。色値表は「dark 基準の参考値」として位置づけ変更 |
| `design-spec.md` §7 | 「既定テーマを Darkest で確定」→「テーマ名を script で取得し table 選択。Darkest 固定は撤回」 |
| `comparison.md` | 判定表の「地色 `#1f1f1f`」を「ホスト解決値（native PANEL_BACKGROUND）」に修正。退行リスクの muted_foreground 記述をテーマ依存に修正 |
| `issues.md` | Issue A を「トークン取得・解決基盤」に再定義（native suite + script + table + fallback）。Darkest 固定の受入条件を撤回 |
| `ae-reference.md` | 変更なし（参照資料として維持）。テーマ一覧に「script が返すのは light/dark/darkest の 3 値、DVA の 6 テーマは内部定義の可能性」を追記 |
| `assets/*.svg` | モックは「dark 基準の illustrative」と注記。実際の色はホスト解決に依存 |

## 5. 未検証事項（実機認定後）

1. `PF_AppGetColor` が Spectrum テーマに追従するか、レガシー値を返すか。
2. `PF_App_Color_LABEL_*` がユーザーカスタムラベル色を返すか。
3. `PF_GetFontStyleSheet` の size が UI スケールを反映するか。
4. `app.getAppTheme()` の ExtendScript での正確な min version（25.0 説 vs UXP 27.0 表記）。
5. AE UI スケール設定がドッキングパネルのポイントサイズ・フォントに効くか。
6. テーマ変更時に native 色が即時更新されるか、再取得が必要か。
7. 高コントラスト（reduced contrast）時の PF 色の変化。
