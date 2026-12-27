# #75 実装 Issue 分解案

依存関係と受入条件のたたき台。Issue 化は #75 の設計承認後に行う。番号は仮。実機でしか確定できない事実は [verification-plan.md](verification-plan.md) に集約し、各 Issue の受入条件は「モック/単体試験で確定できる範囲」と「実機検証待ちの範囲」を分離する。

## Issue A0：ホスト設定取得プリミティブ（aepic-sys + aepic-core）

**目的**：AE ホストの現在値を取得する**生の経路と解決ロジック**を実装する。`ThemeSnapshot` 型と解決ロジックは aepic-core に置き（AE ホスト値の解釈は core の責務）、aepic-panel はそれを `Theme` に写して公開する（design-spec §8.1–8.2）。Darkest 固定は撤回済み。

**変更範囲**
- `crates/aepic-sys/shim.h`：`PFAppSuite4` の最小バインディング（`PF_App_ColorType` enum、`PF_App_Color`(u16×3)、`PF_FontStyleSheet`、`PF_FontName`、`PF_AppGetBgColor`/`PF_AppGetColor`/`PF_GetFontStyleSheet`）。suite 名は `"PF AE App Suite"`、version は **v4=6**（`kPFAppSuiteVersion4`、AE 10.0 凍結。Panelator が実使用する唯一の実績ある版で、必要な全関数を含む）。Adobe ヘッダは同梱しない。
- `crates/aepic-core/src/ae.rs`：`Ae::acquire_suite(name, version)` を追加し `spbasic.AcquireSuite` を呼ぶ。取得した `PF AE App Suite` handle は `Ae` が保持し、既存 `Drop` の `ReleaseSuite` 列に追加して一体解放（所有者を `Ae` に一本化、host-settings.md §2.5）。
- `crates/aepic-core/src/host_settings.rs`（新設）：`ThemeSnapshot`（解決済みトークン一式、純粋データ型）・`HostSettingsState`・取得プリミティブ（`RawHostColors`/`RawHostFont`/`HostThemeName`/`UseReducedContrast`）・script feature detection・**解決ロジック**（優先順位・fallback・table 選択、host-settings.md §2.1/§2.6）。
- script 経路：`execute_script` で `app.getAppTheme()`/`getAllowedAppThemes()`/`getUseReducedContrast()` を feature detection 付きで呼ぶ。`scripting_available()` false やメソッド欠落時は table/approx に降格。

**依存**：なし（最初）

**受入条件**
- `cargo test -p aepic-core` 合格。suite 取得失敗・script 失敗・未知テーマ名の各フォールバックを単体試験で確認（C3–C6, C12, C13, C16 の mock）。
- `HostSettings` 状態機械（`Uninit`/`Resolving`/`Resolved`/`Stale`/`Degraded`）の遷移を単体試験で検証（host-settings.md §2.5）。
- 実機での取得成功は認定後（verification-plan.md V1–V8）。

## Issue A：動的テーマ基盤・公開 API（aepic-panel）

**目的**：`ThemeSnapshot`（aepic-core）から `Theme` を構築する単一 SoT を作り、ホスト設定に追従する。design-spec §8.2 の公開 API を実装する。

**変更範囲**
- `crates/aepic-panel/src/host_settings.rs`（新設）：`HostSettings` の公開ラッパー（aepic-core の解決ロジックを呼び、`ThemeSnapshot`/`HostSettingsState` を保持）。`resolve(&mut self, ae: &Ae)`/`refresh(&mut self, ae: &Ae)`/`snapshot()`/`state()`/`cpui_theme()`。**所有者は生成アプリ（`PanelApp`）**で、`CpuiHost` は `&Ae` に到達できないため `HostSettings` を受け取らない（design-spec §8.0–8.1）。
- `cpui_host.rs`：`CpuiHost::new_themed(app, w, h, scale, source: F)` を追加（`F: Fn(&A)->Theme`）。`frame()` 先頭で `source(&self.app)` を評価し `ctx.theme()` と差分があれば `ctx.set_theme`（`Context::set_theme` は公開 API、`context/settings.rs:36-41`）。既存 `new` は `Theme::dark()` のまま残す。
- `panel_view.rs`：`PanelBackend` に `fn theme_background(&self) -> Option<(f64,f64,f64)>` を追加（`CpuiHost` が `ctx.theme().background` を返す）。NSView layer background を install 時と frame 後の差分で `theme_background` に連動（`Theme::dark()`/`#18181b` 直書きを廃止）。
- `plugin_macro.rs`：`CpuiHost::new` → `CpuiHost::new_themed(app, w, h, 1.0, |a| a.host_theme())` に変更。`host_theme()` は生成アプリが実装するメソッド。
- 更新契機：生成時（`PanelApp::new` で `resolve`）・`App::ui` の `maybe_refresh` に相乗りした間引きポーリング・`AEGP_IsShown` 表示再開・手動 `refresh_theme`（host-settings.md §2.2）。再描画・再レイアウト規則は §2.5。
- lib.rs：`pub mod host_settings` 追加、`HostSettings`/`HostSettingsState`/`ThemeSnapshot` を re-export。

**依存**：A0

**受入条件**
- `cargo test -p aepic-panel` 合格。
- 画面外描画で `background` が `ThemeSnapshot` と全フレーム・全サイズで一貫。
- theme source のモック（`Fn(&A)->Theme` を差し替え）で `ctx.set_theme` が呼ばれ、再描画・再レイアウト規則（host-settings.md §2.5）が確認できる。
- `PanelBackend::theme_background` が NSView layer 色を `ThemeSnapshot.background` に連動することを install/変更後の両方で確認。
- `#69` のラベルコントラスト試験が引き続き合格。
- 公開 API が design-spec §8.5 の保証範囲を満たす（全トークンが必ず値を持つ・状態機械に従う・fallback まで降りる）。

## Issue B：タイポグラフィ・見出し階層（template）

**目的**：見出し逆転を解消し、本文 13px/補助 11px の階層に整理。

**変更範囲**
- `template/src/ui.rs`：`heading()` の使い方を見直し、セクション見出しを `text_sm`+`muted_foreground`、画面主見出しを `text_base`+`MEDIUM` に。
- `template/src/catalog.rs`：同様。

**依存**：A（ThemeSnapshot 確定後）

**受入条件**
- 生成物の見出しが本文より大きくならない（画面外描画で確認）。
- 日本語長文での truncate/wrap が破綻しない（230pt 幅で確認）。
- `ui::section_heading`/`ui::screen_heading` ヘルパーが design-spec §8.3 のシグネチャで提供される。

## Issue C：状態色・選択/ホバー/フォーカス（template + 必要なら cpui widget）

**目的**：「選択 A・ホバー B」の区別、semantic 色の追加。

**変更範囲**
- template のリスト行・ラベルチップ・ボタンで `hover`/`active`/`focus_within` フックを使用。
- `selected_hover` 相当の合成を widget 側で実装（Theme に無いため）。
- `danger`/`warning`/`success` を Spectrum 値に。

**依存**：A

**受入条件**
- 選択行とホバー行が同時に存在する状態で視覚的に区別できる（画面外描画で確認）。
- disabled/hover/focus の各状態が Spectrum の ALIAS_HIGHLIGHT 系に近い。
- `selected_hover` 相当の合成が widget 側で実装され、C7/C14 のモックで確認できる。

## Issue D：ラベル色・チップ（template logic/catalog）

**目的**：ラベル色をホスト解決値へ。`PF_App_Color_LABEL_*` が取れれば実ユーザー値、不可なら AE 既定 16 色 table。チップの状態分化も行う。

**変更範囲**
- `template/src/logic.rs`（または相当）：`LABEL_COLORS` を `HostSettings` のラベル色（native → table → approx の順）に接続。
- `template/src/ui.rs`：チップ 30→24px、active ring 追加、hover≠active。
- 番号文字色の自動コントラスト選択を追加（AE 色はくすんでいるため白文字が読めない色がある）。

**依存**：A, C

**受入条件**
- 17 色全てで番号が 4.5:1 以上（#69 の試験を拡張）。
- hover と active が視覚的に異なる。
- `ui::label_chip` が design-spec §8.3 のシグネチャで提供され、`HostSettings` の `label_chip[i]` を参照する。
- `PF_App_Color_LABEL_*` がユーザー値を返すかは V2 の実機検証待ち。返さない場合は AE 既定 16 色 table を使い、制限を仕様として明記。

## Issue E：ボタン・入力・選択の ghost/CTA 整理（template catalog）

**目的**：塗り過多の解消、CTA 1 個化、幅の可変化。

**変更範囲**
- `catalog.rs`：`.primary()` の使用箇所を ghost に変更、CTA は確定操作のみ。
- select/slider/text_input の固定幅を `w_full`/`min_w` に。
- gap/padding を 4/8/12 に整理。

**依存**：A, B

**受入条件**
- 230/360/640pt で全コントロールが破綻しない（画面外描画で確認）。
- CTA ボタンが画面に 1 個以下。
- `ui::ghost_button`/`ui::cta_button`/`ui::danger_button` が design-spec §8.3 のシグネチャで提供され、`.primary()` の直書きを置き換える。

## Issue F：アイコン・タブ・区切り・コンポーネント公開 API（template）

**目的**：`tabs_underline` 新設、アイコン対応表の適用、区切り整理、design-spec §8.3 のコンポーネントヘルパーを生成テンプレートに実装。シグネチャは cpui 0.1.4 の実 API（`App::ui(&mut self, ui: &mut Ui)`、`Response::clicked()` パターン）に合わせる。

**変更範囲**
- `template/src/ui.rs`（または `components.rs`）：`ui::tabs_underline`/`ghost_button`/`cta_button`/`danger_button`/`label_chip`/`section_heading`/`screen_heading` を実装。nav を `tabs_underline` に。
- `template/src/catalog.rs`：操作に応じたアイコン適用（design-spec §3.2）。
- `template/src/lib.rs`：`pub mod ui`/`components` の公開面を整理し、生成物の開発者が `crate::ui::` 経由で使えるようにする。

**依存**：A, E

**受入条件**
- nav が AE パネルタブに近い下線型（画面外描画で確認）。
- アイコンが design-spec §3.2 の対応表に従う。
- design-spec §8.3 の全コンポーネントが公開シグネチャ（`Response` 返却・`Option<usize>` 返却の `tabs_underline` を含む）で提供され、design-spec §8.4 の使用例がそのままコンパイルできる。
- 開発者が色・フォント・状態色・寸法を個別に指定しなくても AE 外観に適合することを、生成物のコードレビューで確認。
- `PanelApp` に `host_settings: HostSettings` フィールドと `host_theme()`/`refresh_theme()`/`maybe_refresh_theme()` が実装され、`plugin_macro.rs` の `new_themed` 呼出と整合する。

## Issue G：スクロールバー・行高・密度の実機計測と確定（調査）

**目的**：暫定値（行高 24px、本文 13px、padding 12px）を実機計測で確定し、verification-plan.md V1–V8 の結果を設計に反映する。

**依存**：実機認定（#68 系）。それまでは暫定値で進める。V1–V8 の確認手順は verification-plan.md §1。

**受入条件**
- AE 標準パネルの行高・フォントサイズ・padding を実測し、暫定値との差を記録。
- V1–V8 の各項目について、実測値・期待値・設計への影響・取れない場合の代替動作を verification-plan.md に記録。
- 差があれば Issue A–F の値を更新し、host-settings.md §2.1 の優先順位・design-spec.md §1 の値を確定する。

## Issue H：CPUI upstream 貢献判断（調査）

**目的**：scrollbar 色・selected+hover・letter-spacing・**透過 Offscreen + カスタムフォント**等、CPUI に不足する機能の upstream issue 化。静的調査は完了済み（design-spec §5）：scrollbar 色は `ui/scroll.rs` がテーマ非公開の内部導出、selected+hover は `ui/table.rs` が排他合成、letter-spacing は `TextSpec` にフィールド無し、フォントは `Offscreen::with_fonts` が doc(hidden) かつ不透明固定で `set_transparent` が pub(crate)。

**依存**：C, F

**受入条件**
- 不足機能の一覧と「aepic 側で回避可能か / upstream 必要か」の判定表（design-spec §5 の境界結論を Issue 化）。
- 優先度: **透過+フォント**（AE フォント適用の前提、`new_transparent_with_fonts` 相当）> scrollbar 色 > selected+hover > letter-spacing。
- upstream issue を切る場合は cpui repo への issue 作成（権限確認後）。

## 依存グラフ

```
A0 (host settings primitives) ── A (dynamic theme + public API) ──┬── B (type)
                                                              ├── C (states) ──┐
                                                              ├── D (labels) ──┼── F (icons/tabs/components)
                                                              └── E (buttons/layout) ──┘
G (実機計測 + V1–V8) は A0–F と並行、結果で table/fallback 値と優先順位を確定
H (CPUI upstream) は C/F の後
```

## 推奨統合先とその技術的根拠

- **v0.3.0 固定候補 `b4e3729` には含めない**。理由: (1) `b4e3729` は release-0-3-0 の検証対象として固定済みで、変更は RC 判定を無効化する。(2) A0 は aepic-sys/aepic-core に新規 suite バインディングを追加し、A は `CpuiHost` の公開 API を変更するため、v0.3.0 の「Starter Experience 完成」という範囲を超える。(3) 実機検証（V1–V8）が未了で、native 値の正しさが未確認のまま固定候補に入れると、後で「native がレガシー値を返す」ことが判明した場合に v0.3.0 の UI が誤った色で固定されるリスクがある。
- **v0.4.0 API 系列（#72/#74）とは独立して進められる**。#75 は UI/UX 改善であり、#72 の `PanelRequest` API や #74 の変更とはコード上の依存がない。ただし A0/A は aepic-core/aepic-panel の公開面を拡張するため、v0.4.0 の API 凍結スケジュールとは調整が必要。
- **推奨：v0.4.0 または v0.5.0 の対象**。A0–F はモック/単体試験で完結する範囲が多く、実機検証（G）を待たずに実装を進められる。G の結果が出た時点で table/fallback 値と優先順位を微調整する二段階を推奨。
- **公開 API の扱い**: design-spec §8.5 の保証範囲（全トークンが必ず値を持つ・fallback まで降りる・状態機械に従う）を満たす。`HostSettings`/`ThemeSnapshot` は公開する — 開発者が「自分のコンポーネントでホスト色を使いたい」場合に AE 設定の再実装をさせないため。native/script 値が AE の実値と一致することは保証しない（L4 未検証）が、fallback まで降りるため「値が無い」状態にはならない。
