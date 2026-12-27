# #75 ホスト設定の取得・解決・追従設計

再監査指摘への対応。**Darkest 固定を撤回**し、AE ホストの現在値を第一の情報源とする動的デザイントークン基盤を設計する。既存の Spectrum/DVA 調査（[ae-reference.md](ae-reference.md)）はフォールバック表と部品寸法の参照資料として維持する。

## 1. 取得経路の棚卸し

対象: aepic が生成する macOS arm64 AEGP ドッキングパネル。ローカル参照ヘッダと [#75 が固定した公開 SDK 写し](https://github.com/AdoreLowen/AE-UTF8-Fixer/blob/3f632efe41ac6c1594a44975e1892dbf8d1c631c/AE_SDK/Headers/AE_EffectSuites.h#L351-L537) を静的根拠に用いる。ローカル参照版の正確な SDK 版、バイト同一性、対象ホストでの実行結果は未確認。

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
| Suite 4 取得 | [`AE_EffectSuitesOld.h:141–159`](https://github.com/AdoreLowen/AE-UTF8-Fixer/blob/3f632efe41ac6c1594a44975e1892dbf8d1c631c/AE_SDK/Headers/AE_EffectSuitesOld.h#L141-L159)。共用 `AEGP_SuiteHandler.h:570–572` はアクセサであり利用実績ではない | [Panelator 共通部](https://github.com/bryful/F-s-PluginsProjects/blob/db6dad3959522cfcd593dfe12a9fa4ad022d31e3/Legacy/AEGP/Panelator/PanelatorUI.cpp#L28-L50) が取得。Mac 版は共通部に委譲するが Windows と同じ描画経路ではない | macOS arm64 AEGP は未確認。`Ae` が保持する `SPBasicSuite` は呼出経路の根拠のみ | 未 |
| `PF_AppGetColor`（パネル色） | 同上 | [Panelator Windows](https://github.com/bryful/F-s-PluginsProjects/blob/db6dad3959522cfcd593dfe12a9fa4ad022d31e3/Legacy/AEGP/Panelator/Win/PanelatorUI_Plat.cpp#L46-L97) で `PANEL_BACKGROUND` 等。[Mac 版](https://github.com/bryful/F-s-PluginsProjects/blob/db6dad3959522cfcd593dfe12a9fa4ad022d31e3/Legacy/AEGP/Panelator/Mac/PanelatorUI_Plat.cpp#L32) の同じ色照会は確認できない | macOS 未確認 | 未 |
| `PF_AppGetColor`（`LABEL_*`） | 宣言あり | Windows のパネル色照会はラベルの使用実績ではない。Mac も未確認 | macOS 未確認 | 未 |
| `PF_AppGetBgColor` | 宣言あり | PF エフェクト ColorGrid の背景色変換例。AEGP パネル実績ではない | macOS AEGP 未確認 | 未 |
| `PF_GetFontStyleSheet` | 宣言あり | Panelator の取得・色照会からは証明できない（両 OS とも getter 実績未確認） | macOS 未確認 | 未 |
| ExtendScript 設定 | SDK の L1 対象外。[AE Engineering 回答](https://community.adobe.com/questions-529/the-new-spectrum-ui-in-after-effects-25-0-58148/index2.html) が根拠。UXP の版情報は適用しない | サンプル実績とは別 | 対象 AE で個別に feature detection | 未 |

Suite 名・版定数・構造体は組で扱う。`"PF AE App Suite"` の第一候補は `PFAppSuite4`（定数値 `6`、AE 10.0 凍結）。Suite 5（`7`）と Suite 6（`1`）は本用途に不要で試行しない。これは採用方針であり取得成功や他版の取得不能の断定ではない。

監査で照合した公開 SDK 写しでは、色識別子は `NONE`/`NUMTYPES` を除き 86 個（`0–80`、`1000–1004`）。`428–444` は `LABEL_0..16` のローカル参照ヘッダの行番号であり enum 値ではない。版差は使用 SDK の名前付き宣言で吸収し、数値範囲の走査や未知の識別子の補完は行わない。

### 1.1 色トークン

| トークン群 | 代表値 | 取得経路 | SDK/出典 | 型・値域・単位 | 呼出時点 | 失敗時 |
| --- | --- | --- | --- | --- | --- | --- |
| パネル背景 | `PF_App_Color_PANEL_BACKGROUND`（enum 値 1000） | **native** `PF_AppGetColor` | Suite 4。利用実績と対象環境の未確認範囲は §1 の表を参照 | `PF_App_Color` = `A_u_short`×3、各 0–65535（`AE_EffectSuites.h:476–481`）。`/65535` の正規化は ColorGrid を参照 | §2.2 | table → approx |
| アプリ背景 | `PF_AppGetBgColor` | **native** 同上 | 同上（`AE_EffectSuites.h:521`） | 同上 | 同上 | table → approx |
| 本文/枠/ボタン/状態色 | `TEXT` は本文の取得候補。旧 UI の `FRAME`/`BUTTON_*` 等は宣言されているが Spectrum 固有の役割と同一視しない | `TEXT` のみ **native**、残りは table | `AE_EffectSuites.h:354–463`。Panelator Windows の専用色の利用は §1 | 同上 | §2.2 | table → approx |
| ラベル照合値 | `PF_App_Color_LABEL_0..16` | **native** `PF_AppGetColor` | 並びと意味は V2 で照合 | RGB u16×3 | §2.2。表示値とは分離 | 照合値なし。表示は成否に関係なく参照色＋番号 |
| タイムライン系 | `PF_App_Color_TLW_*` | 参照のみ。取得対象外 | `AE_EffectSuites.h:354–463` | — | — | table |
| Spectrum 固有トークン（選択ティント・フォーカスリング・semantic 色等） | `ALIAS_HIGHLIGHT_*`, `STATUSLIGHT_*`, `TABS_FOCUS_RING` | **table**（native API に対応 enum なし） | `DVAColorThemesV6.xml`（ae-reference.md） | hex | テーマ名確定後に table 選択 | approx（Dark/Darkest の中間値） |
| テーマ名 | `"light"`/`"dark"`/`"darkest"` | **script** `app.getAppTheme()` | Adobe AE Engineering 回答。ExtendScript の正確な対応版は未確認 | string | §2.2 | 既定テーマの表 → approx |
| 利用可能テーマ一覧 | `getAllowedAppThemes()` | **script** | 同上 | string[] | 初回 | 空配列扱い |
| Reduced Contrast | `app.getUseReducedContrast()` | **script** | 同上。高コントラスト設定と同義ではない | `Option<bool>`：`Some(true)` / `Some(false)` / `None` | §2.2 | 欠落・例外・非 boolean は `None` |
| 旧 API | `app.themeColor(r,g,b)` | **script（旧）** | ExtendScript の削除版は本設計の前提にしない | — | — | 使用しない |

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

比較対象外: Drawbot の既定フォントサイズは supplier が必要、Overlay Theme の線幅・頂点寸法は Comp/Layer 用、`GetSnapSizes` はプラグインが提示する寸法。ScriptUI の `applicationFonts` / `measureString` / `preferredSize` も ScriptUI 内の参照値に限る。ドッキングパネルの寸法、文字幅、標準アイコン形状・意味を取得する API として使わない。

### 1.4 取得可否のまとめ

- **取得候補**: 名前で選んだパネル/アプリ色、照合用ラベル RGB、フォント記録、テーマ名と Reduced Contrast。macOS での成功・値の意味・追従性は未確認。
- **テーマ名→RGB の対応表が必要**: `PF_App_ColorType` の列挙は Spectrum の全トークンを網羅しない。選択/フォーカス/semantic などは表から解決する。
- **取得できない**: AE UI スケール専用値、行高・余白・アイコン寸法の直接値 → Spectrum/DVA table と固定近似。
- **重要な留保**: Spectrum 追従は V1/V6/V8、カスタムラベルの番号対応と追従は V2 で照合する。取得成功だけではカスタム色を採用しない。

## 2. 解決と更新の設計

### 2.1 解決優先順位（トークンごと）

```
1. ユーザー明示上書き（生成アプリ側が Theme をカスタマイズした場合）  … 最優先
2. 対応が定義された表示用の native 色                                … 取得値
3. script で選択したテーマ／設定対応行                                … 参照値
4. 共通行・既定表（DVA/Spectrum 等を参照した独自の対応表）             … 参照値
5. 明示した固定代替値（design-spec の approx 値）                       … 最終 fallback
```

- 背景・本文など意味が対応する成功値は候補として優先する。欠落・エラー・対象環境でレガシーと確認された対応は table に降格する。色の不一致だけでレガシーと決めない。選択/フォーカス/semantic は table、フォントは名前・番号・size/style を診断にのみ記録する。
- Reduced Contrast は tri-state のまま保存し、成功したテーマ名とは独立に扱う。表の切替は設定の true/false に対応付け済みの参照行に限る。初期の表はテーマ共通行のみとし、V7 で対応付けるまで設定別の色差を合成しない。対応行なし・`None` はテーマ共通行（テーマ不明なら既定の dark 行）を使い、false を代入せず、境界線・文字を一律に強調しない。
- **ラベル色**: V2 で番号対応・カスタム追従を確認し採用条件を別途更新するまでは、常に AE 既定 16 色＋None の参照色（欠落時 approx）と番号を表示する。取得した `LABEL_*` は照合用であり、有効な RGB でも表示値にしない。

### 2.2 更新契機

| 契機 | 処理 | コスト・実装上の根拠 |
| --- | --- | --- |
| パネル生成 | 完全な代替 snapshot を先に構築し、`PanelApp::new` で native と script を同期取得。初回成功分を反映してから install | AE メインスレッド。時間は未計測 |
| 継続表示 | 描画前に単調時計で判定。native は前回試行から **2 秒**、script は **30 秒** で更新対象。主要 RGB の差分を条件にせず、それぞれ独立に取得する | native の表示用は `PANEL_BACKGROUND`、`TEXT`、`GetBgColor`。Labels 用の名前付き 17 件と書体 `APP` は照合用。script は設定を独立に feature detection し、呼出を 1 回に束ねる |
| 表示再開 | 既存 `Ae::panel_visibility` の `shown` を描画前に 400ms に 1 回まで照会。`false → true` を観測したフレームでは両経路を試行 | 判定時に非表示が確認できたら取得を見送る。照会失敗を非表示にせず、非表示を観測できなかった場合も絶対期限をリセットしない |
| 手動更新 | 要求フラグだけを立て、次の表示フレーム前に両経路を試行。描画中の要求は次フレーム | 同時に期限到来・再表示した場合も各経路 1 回 |

- 既存 `App::ui` の `ui.request_repaint_after(400ms)` を維持し、その wake が起こすフレームの先頭で更新する。通常の wake 配送時、変更から試行開始までは最大 **2.4 秒（native）／30.4 秒（script）**。停止中・ホスト遅延・getter 実行時間はこの上限に含まず、期限後に配送された最初のフレームで試す。再表示を観測できず期限前に復帰した場合は前世代を描き、期限までの最新値は保証しない。成功値が新しいことも実機確認までは保証しない。
- `dispatch_idle_hook` はキューを drain した後 `on_idle` も呼ぶ（`plugin.rs:419–433`）。追加 idle hook や `on_idle` へのテーマ処理追加は不要。getter は描画前の上記契機に限定し、設定を書かない。試行時刻は呼出前に記録し、再入では再取得しない。新規 wake や UI からの明示要求が独自に script を起動することはない。

### 2.3 キャッシュと失効

- 経路ごとに最終試行結果を保持する。期限前は最新の試行結果を再利用するが、試して失敗した項目の前回成功値を持ち越さない。native getter の鮮度自体は V6 の対象。
- 失効条件: suite の `ReleaseSuite`（プラグイン終了時）、script エンジン利用不可（`scripting_available()` false → script 経路をスキップし table/approx へ）、`PF_Err` 非 0 → 該当トークンを fallback に降格。
- 部分失敗: 色は取れるが script が失敗 → native 色 + 既定テーマ table。script は取れるが native suite が無い（旧 AE）→ script テーマ名 + table + approx。

### 2.4 描画への反映

- 取得・解決と snapshot の差替は `CpuiHost::frame` の描画前コールバックだけで行う（初期化を除く）。`App::ui` は選択の更新と 400ms wake を維持するが、テーマの取得・差替は行わない。
- 同一 snapshot から CPUI `Theme`、ラベルの描画値、NSView 背景、レイアウトを決める。`Theme` にない色も描画ノード差分で反映する。設置とフレーム提示の境界は [design-spec.md §8.2](design-spec.md#82-テーマ層cpuihost-への統合) に従う。
- **文字・フォント**: `PF_GetFontStyleSheet` でフォント名は取得できるが、**cpui 0.1.4 の公開 API では透過 Offscreen に `FontSet` を渡せない**（§1.2「フォントの CPUI 適用」）。したがって AE フォント名は `ThemeSnapshot.font_family` に記録するのみで、実際の描画はプラットフォームフォントにフォールバックする。upstream で透過+フォント指定の公開 API が追加された時点で有効化する二段階とする（Issue H）。
- 再レイアウト・当たり判定は §2.5 に従う。

### 2.5 ライフサイクル仕様（取得・更新・失効・再描画・終了）

`HostSettings` の状態機械を確定する。実装はこの状態遷移に従う。

| 状態 | 意味 | 描画に使う値 | 遷移契機 |
| --- | --- | --- | --- |
| `Uninit` | 生成直後、未取得 | 完全な table/approx | `resolve()` 呼出 |
| `Resolving` | 取得中（期限が来た経路だけ） | 公開済み snapshot（初回は完全な table/approx）。再入で新たな取得はしない | 取得完了で `Resolved` または `Degraded` |
| `Resolved` | 全経路成功 | `ThemeSnapshot`（native 優先値 + table 補完） | 差分検出・契機で `Stale` へ |
| `Stale` | 期限到来・再表示・明示要求による再解決待ち | 前回の完全な `ThemeSnapshot` | 描画前に `Resolving` |
| `Degraded` | 一部または全部の経路が失敗 | 失敗項目だけ降格。テーマ名失敗は既定テーマ、Reduced Contrast 失敗は `None` | `Resolved` と同じ契機で `Stale`。回復に RGB 差分を要しない |

**不変条件**

1. `ThemeSnapshot` は常に完全（全トークンに値がある）。部分的に「未解決」のトークンを UI に渡さない — 解決時に fallback まで降りて確定させる。
2. 描画は `Resolved`/`Stale`/`Degraded` のいずれでも常に直前の完全な `ThemeSnapshot` を使う。`Resolving` 中に frame が来た場合は前回値で描画する（`Stale` と同じ扱い）。
3. 通常の install は `PanelApp::new` の初回取得終了後。再入時は公開済み snapshot または完全な代替値を使い、同じパネルの描画中は別世代を提示しない。

**失効・破棄**

- パネル破棄で wake と取得を止めて snapshot を破棄。DeathHook の `PluginState::drop` では `Ae` の解放前に寿命を失効させ、残った wake が refcon を借用しないよう描画前に拒否する（design-spec §8.2）。パネルを開き直しても suite 所有者は増えない。
- **suite の所有者は `Ae` に一本化する**: `Ae` は entry で `spbasic` を保持し（`ae.rs:126-141`）、既存 `Drop` が 12 suite を `ReleaseSuite` する（`ae.rs:336-360`）。`PF AE App Suite` の acquire 結果も同じ `Ae` が保持し、同じ `Drop` で解放する。`HostSettings` は `&Ae` を借りて解決するだけで suite handle を所有しない — これにより「誰が acquire し誰が release するか」の一意性を保ち、`HostSettings` が app より長生きする経路（無いが）でも二重解放にならない。script 側に保持物は無い（`execute_script` は呼出ごとに完結、`script.rs:60-117`）。
- `Ae` はテーマ経路の最初の試行で Suite 4 を任意取得し、成功 handle のみ保持する。取得失敗で `Ae::new` やパネル生成を失敗させず、次の native 更新契機で未取得なら再試行する。成功後は取得を繰り返さず、getter 失敗のみ該当値を降格。成功した acquire に対応する release は `Ae::drop` の一度だけ。
- script エンジンが利用不可（`scripting_available()` false、ExtendScript 無効化設定）: script 経路のみ無効化し `Degraded`（native 色 + 既定テーマ table）。パネル全体は動作継続。

**再描画・再レイアウトの規則**

| 変更種別 | 再描画 | 再レイアウト | 当たり判定 |
| --- | --- | --- | --- |
| 使用色のみ（ラベル地と番号文字を含む） | 必要 | テーマ変更を理由とする寸法の無効化は不要 | 同じ rect |
| 描画に使う書体・サイズ・ウェイト・文字メトリクス | 必要 | **必要**（同サイズの別書体も含む） | `widget_rects` で再計算・検証 |
| 書体・ラベル等の照合記録のみ | 不要 | 不要 | 不変 |
| 行高・余白トークン変更 | 必要 | 必要 | 同上 |

- フォントメトリクスの比較対象は **実描画値**。CPUI 0.1.4 では取得した AE 書体は照合記録に過ぎず、同サイズで取得名が変化しても描画・配置には影響しない。CPUI 内部の通常フレーム処理を省略できるとは保証しない。

### 2.6 解決済みトークン対応表（全トークン）

Proof 要求の「全トークンの取得元・適用条件・型・単位・保証範囲・優先順位・代替値」を一表に集約する。優先順位は §2.1 の 1–5（ユーザー上書き > native > script→table > table > approx）。

**番号の読み方**: ①=ユーザー上書き、②=native、③=script 経由の table 選択（テーマ名・コントラストで table の行/列を選ぶ）、④=table/derived（script 非依存の Spectrum 定数、または table 値からの合成）、⑤=approx 固定値。色トークンでは ③と④の境界は「script のテーマ名が選択に必須かどうか」で、テーマ依存の table 参照は ③、テーマ非依存の Spectrum 定数は ④ とする。

#### 色トークン

| design token | 解決ソース（優先順位順） | 型・単位 | 適用条件 | 保証範囲 | 代替値（最終 fallback） |
| --- | --- | --- | --- | --- | --- |
| `background` | ①user ②`PF_AppGetColor(PANEL_BACKGROUND)` ③table `PANEL_BACKGROUND_COLOR` | `Rgba`/hex | 常時 | macOS 取得・鮮度・意味は未確認 | dark `#333333` / darkest `#1f1f1f` / light `#f0f0f0` 系 |
| `app_background`（窓地） | ②`PF_AppGetBgColor` ③table | 同上 | 常時 | 同上 | `background` と同値 |
| `foreground` | ②`PF_AppGetColor(TEXT)` ③table `BODY_TEXT_COLOR` | 同上 | 常時 | native の意味対応は V8。地色に対する可読性を満たさない組は表の対へ降格 | テーマ別 `BODY_TEXT_COLOR` |
| `muted_foreground` | ③table `TABLE_HEADER_TEXT_COLOR`/`TEXTFIELD_PLACEHOLDER` | 同上 | 常時 | 参照値 | テーマ別値 |
| `surface`（浮き面） | ③table `CARD/POPOVER_BACKGROUND_COLOR` | hex | 常時 | 参照値 | dark `#262626` / darkest `#2e2e2e` |
| `muted`（ホバー面） | ③derived: `ALIAS_HIGHLIGHT_HOVER`（白 7–8%）を背景に合成 ⑤approx | `Rgba`（alpha 合成） | 常時 | derived の合成は設計値。native 対応 enum なし | 白 8% 合成 |
| `border` / `border_strong` | ③table `TABS_RULE_COLOR`/`TEXTFIELD_BORDER_COLOR` | hex | 常時 | 参照値 | テーマ別値 |
| `accent` | ③table `BUTTON_CTA_BACKGROUND_COLOR`/`TABS_FOCUS_RING_COLOR` | hex | 常時 | 参照値 | `#1573e6`（dark/darkest 共通） |
| `accent_hover`/`accent_active`/`ring`/`selection` | ③derived: accent から `with_accent` 相当の導出 + table `ALIAS_HIGHLIGHT_*` の alpha | `Rgba` | 常時 | **derived**: alpha 値は Spectrum 定義（L1） | accent `#1573e6` + alpha 0.15–0.30 |
| `selected_hover` | ③derived: `ALIAS_HIGHLIGHT_SELECTED_HOVER`（青 25–30%） | `Rgba` | 選択行の hover 時 | table のみ | accent @0.30 |
| `secondary`/`secondary_foreground` | ③table の ghost ボタン地・文字 | hex | 常時 | 参照値 | テーマ別値 |
| `danger`/`warning`/`success`/`info` | ③table `STATUSLIGHT_*_DOT_COLOR`（native 対応 enum なし） | hex | semantic 表示時 | table のみ | dark/darkest 値（design-spec §1.1） |
| `tooltip`/`tooltip_foreground` | ④table `TOOLTIP_*`（テーマ非依存）②CPUI `theme.tooltip` | hex | tooltip 表示時 | table + CPUI 既定 | `#737373`/`#ffffff` |
| `label_chip[i]`（i=0..16） | ④AE 既定 16 色＋None の参照表 → ⑤approx | hex | ラベル表示時 | `LABEL_*` は照合のみ。表示は番号と 4.5:1 以上の番号文字を維持 | ae-reference.md §AE 既定ラベル色 |
| `scrollbar` | CPUI 既定 | — | スクロール時 | `foreground` から内部導出。専用公開トークンなし（design-spec §5） | CPUI 既定 |

#### タイポグラフィ・寸法トークン

| design token | 解決ソース | 型・単位 | 適用条件 | 保証範囲 | 代替値 |
| --- | --- | --- | --- | --- | --- |
| `font_family` | ②`PF_GetFontStyleSheet(APP)` の fontName を `ThemeSnapshot` に記録。**CPUI 適用は blocked**（透過 Offscreen に FontSet を渡す公開 API が cpui 0.1.4 に無い、§1.2）→ 実描画は ⑤プラットフォームフォント | 文字列（`A_char[256]`）→ `Font`（将来） | 全テキスト | **記録のみ保証**。upstream API 追加後に `FontKind::Custom` で適用予定。fontdb が AE 同梱フォントを解決できるかは未確認 | システムフォント（SF）で確定 |
| `font_size_base`/`font_size_sm`/`font_size_lg` | ⑤固定値。取得した size/style は照合のみ | px（論理） | 全テキスト | 取得値の単位・UI スケールとの関係は V3 で確認 | 13 / 11 / 15 px（暫定）。`Theme.font_size*` に適用 |
| `line_height`/`letter_spacing` | ⑤approx（Spectrum 値） | px / em | 全テキスト | **保証なし**。SDK に API なし、CPUI に letter-spacing 機構なし（`TextSpec` に該当フィールド無し） | Spectrum `line-height 1.5` |
| `control_height_*` | ⑤approx（Spectrum `*_HEIGHT`=32px） | px | ボタン/入力/選択 | table のみ（native 対応なし） | 24/32/40 |
| `row_height` | ⑤approx（暫定 24px） | px | リスト行 | **暫定**。実機計測待ち | 24px |
| `radius_*` | ⑤approx（Spectrum `BORDER_RADIUS`） | px | 全コンポーネント | table のみ | 2/4/4 |
| `spacing`/`padding` | ⑤approx（4/8/12 リズム） | px | 全コンポーネント | 設計値 | 4/8/12 |
| `ui_scale`（AE 側） | none。取得した size から推定しない | 倍率 | 全体 | AE UI スケール専用 API は未発見 | backing scale（`CpuiHost.scale`）のみ対応 |

#### 解決の適用条件（いつ・どの経路を使うか）

- **常時**: 色・フォント・寸法の全トークン。パネル表示中は常に解決済み `ThemeSnapshot` が存在する。
- **semantic 色**（danger/warning/success）: 対応コンポーネントが使う時のみ参照。未使用なら解決をスキップしてよい（コスト削減）が、`ThemeSnapshot` には常に値を持たせる（§2.5 不変条件 1）。
- **label_chip**: 表示値と native 照合結果を分離する（§2.1）。照合は Labels を持つ構成の native 更新時だけ。
- **script 経路**: 初回・期限到来・観測済みの再表示・手動要求のみ（§2.2）。

## 3. 反証条件（設計の検証計画）

各ケースで「入力 → 採用値と出所 → 描画期待値」を定義。モック・局所試験・認定後のホスト実測を分離する。

| # | ケース | 入力 | 期待される解決 | 描画期待値 | 検証方法 |
| --- | --- | --- | --- | --- | --- |
| C1 | 異なるテーマ（dark vs darkest） | `getAppTheme()` = "dark" / "darkest" | native 色 + 対応 table | 背景・選択色がテーマごとに異なる。同一固定背景で通さない | mock（table 選択ロジックの単体試験）+ 実機（認定後） |
| C2 | 設定だけ変化 | 主要 RGB とテーマ名は一定、`true → false → None` | script 期限。対応行があれば true/false 別を、`None` は共通行を採用 | 通常 wake で 30.4 秒以内に試行。設定は三値のまま、使用色が変わる時だけ描画差、一律強調・再配置なし | mock、実機 V7 |
| C3 | 部分取得（native のみ成功） | PFAppSuite 取得可、script 失敗/無効 | native 色を使用 + 既定テーマ table | 色はホスト値、テーマ依存トークンは既定 table | mock（script 失敗を注入） |
| C4 | 部分取得（script のみ成功） | PFAppSuite 失敗、script 成功 | script テーマ名 → table + approx 色 | 全トークンが table/approx で一貫 | mock |
| C5 | 未知テーマ名 | `getAppTheme()` = "sepia" 等の未知値 | getAllowedAppThemes に含まれない → 既定テーマ扱い + 警告ログ | table の既定（dark 相当）を使用 | mock |
| C6 | 全取得失敗 | suite 失敗 + script 失敗 | 既定の共通行＋approx | 完全な代替値で描画、取得前の再入でも欠落なし | mock |
| C7 | テーマ名だけ変化 | 主要 RGB は同一、script テーマ名のみ変化 | script 期限に再取得し対応する table を選ぶ | 通常 wake で 30.4 秒以内に試行。table 由来の変化を描画し、使用寸法が同じなら配置不変 | mock、実機 V6 |
| C8 | 観測済み非表示から再表示 | 非表示中に設定が変化、復帰時に片経路失敗 | 最初の復帰フレーム前に両経路を試行、失敗項目は共通行/table/approx | 最新値を返した項目だけ追従。全項目の最新性は保証せず、混在フレームなし | mock |
| C9 | ラベルだけ変化 | 主要 RGB は同一、`LABEL_*` だけ別の成功値 | native 期限に照合記録を更新。描画には参照色＋番号 | 通常 wake で 2.4 秒以内に試行。色・配置・当たり判定不変 | mock、実機 V2 は返値の照合のみ |
| C10 | 書体だけ変化 | 主要 RGB と size は同一、`APP` の名前が変化 | native 期限に記録。CPUI 0.1.4 では使用書体は変更しない | 通常 wake で 2.4 秒以内に試行。記録のみなら再配置なし。実描画書体／メトリクスを変更する場合は同サイズでも再配置と rect 更新 | mock、取得値は実機 V3 |
| C11 | backing scale vs UI スケール | Retina 2x + AE UI scale 100%/150% | backing scale は `CpuiHost.scale`、UI スケールは別系統 | 混同しない。UI スケールの影響は未検証として記録 | 実機 |
| C12 | 任意 suite の取得失敗 | `AcquireSuite("PF AE App Suite", 6)` が失敗 | native 色経路をスキップ → script/table/approx へ降格 | 動作継続、`Degraded`。次の native 期限で取得を再試行。成功した取得だけを終了時に一度解放 | mock |
| C13 | script が例外/非文字列を返す | `getAppTheme()` が throw、または `"dark"` 以外の型を返す | 戻り値を検証し、不正値は未知テーマ扱い（C5 と同じ）→ 既定テーマ + 警告ログ | クラッシュしない、table の既定を使用 | mock |
| C14 | 高速連続テーマ切替 | 表示中に dark→darkest→light を短時間に切替 | ポーリングは間引かれ、各遷移で atomic に `ThemeSnapshot` を差し替え。中間フレームの混在色なし | 最終状態が正しく、途中で色が混ざらない | mock（差分検出の単体試験）+ 実機 |
| C15 | 設定とラベルの独立変化 | ラベル RGB だけ変わり Reduced Contrast は `true`、次回 script が失敗 | ラベルは照合のみ。設定は `true → None`、共通行へ | チップは参照色＋番号で 4.5:1 を維持。共通行との差分だけ描画、再配置なし | mock、実機 V2/V7 |
| C16 | フォント取得失敗・未登録 | `PF_GetFontStyleSheet` が空/失敗、または戻り値が非 UTF-8/空文字 | フォント名を検証し、失敗時は `font_family` を未設定のまま `ThemeSnapshot` に記録（描画は常にプラットフォームフォント）。クラッシュしない | クラッシュしない、プラットフォームフォントで描画 | mock（font 名空・非 UTF-8 を注入） |
| C17 | パネルの開き直しとプラグイン終了 | 同一 `PluginState` でパネルを作り直し、その後 DeathHook | パネルごとに完全な初期値から解決、`Ae` の取得済み suite は再利用。終了前に wake と取得を停止 | panel drop で release せず `Ae::drop` で一度だけ解放、終了後に refcon を触らない | mock、実機の lifecycle は未検証 |
| C18 | 非表示を観測できず初回失敗も重なる | 初回両経路失敗、wake 停止、期限超過後の復帰で成功（比較例: 期限前に復帰） | 初回は完全な代替値。復帰時は経過時計で両経路を再試行（期限前は各期限まで前世代） | 期限超過後の最初のフレームで回復。RGB 差分も `false → true` の観測も不要 | mock |
| C19 | 同一フレームの世代 | 色変更を描画前に取得、次の要求は描画中。別ケースで表示用ラベル表だけ変更、CPUI `Theme` は同じ | 前者は描画前に確定、描画中の要求は次回。後者は新しいチップ地＋番号文字を描画ノードへ | CPUI・NSView・ラベル・rect は同じ提示世代。ラベル表だけでも画素更新、rect 不変 | mock と画面外描画の計画 |
| C20 | 互換性と即時操作 | 旧 `plugin!` 利用者は追加メソッドなし。新規生成物で editable な複数選択、次に対象なし／ロック | 旧経路は `new`、生成経路は `new_themed`。各チップ（0 を含む）は既存 `apply_label(id)` | 旧形式の型検査、Starter の初回自動テーマ、押下で即時適用・一回の Undo、編集不可で action なし | 型検査・既存契約の回帰試験の計画 |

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
4. `app.getAppTheme()` の ExtendScript での正確な対応版。
5. AE UI スケール設定がドッキングパネルのポイントサイズ・フォントに効くか。
6. テーマ変更時に native 色が即時更新されるか、再取得が必要か。
7. Reduced Contrast の切替時にどの PF 色・字形が変化するか、設定のみが変化するか。
8. `PF_AppGetColor` が返す色と DVAColorThemesV6.xml の対応関係（native 値と table 値が矛盾した場合の優先順位の最終決定に必要）。
9. `PF_GetFontStyleSheet` の `size`/`style`/`font_numPS0` の単位と意味（ヘッダに記述なし。size が pt かどうか、style のビット構成）。
10. `PF_FontName`（`A_char[256]`）のエンコーディング（ASCII 前提か UTF-8 か。日本語フォント名の扱い）。
CPUI 上流の対応と確認は Issue H の後続作業であり、実機検証の前提ではない。
