# #75 実装 Issue 分解案

依存関係と受入条件のたたき台。Issue 化は #75 の設計承認後に行う。番号は仮。

## Issue A0：ホスト設定取得層（aepic-core + aepic-sys）

**目的**：AE ホストの現在値を取得する経路を実装する。Darkest 固定は撤回済み。

**変更範囲**
- `crates/aepic-sys/shim.h`：`PFAppSuite6` の最小バインディング（`PF_App_ColorType` enum、`PF_App_Color`、`PF_FontStyleSheet`、`PF_FontName`、`PF_AppGetBgColor`/`PF_AppGetColor`/`PF_GetFontStyleSheet`）。Adobe ヘッダは同梱しない。
- `crates/aepic-core/src/ae.rs`：suite 定数 `("PF AE App Suite", 1)` 追加、`AcquireSuite` 経由の取得・解放。
- `crates/aepic-core/src/host_settings.rs`（新設）：`HostSettings` — native 色/フォント + script テーマ名/コントラストの取得と `ThemeSnapshot` への解決。host-settings.md §1–2 の対応表どおり。
- script 経路：`execute_script` で `app.getAppTheme()`/`getAllowedAppThemes()`/`getUseReducedContrast()` を feature detection 付きで呼ぶ。`scripting_available()` false やメソッド欠落時は table/approx に降格。

**依存**：なし（最初）

**受入条件**
- `cargo test -p aepic-core` 合格。suite 取得失敗・script 失敗・未知テーマ名の各フォールバックを単体試験で確認。
- 実機での取得成功は認定後（host-settings.md §5 の未検証事項）。

## Issue A：動的テーマ基盤（aepic-panel）

**目的**：`ThemeSnapshot` から `Theme` を構築する単一 SoT を作り、ホスト設定に追従する。

**変更範囲**
- `crates/aepic-panel/src/theme.rs`（新設 or 既存拡張）：`ThemeSnapshot` → `Theme` 変換。dark/darkest/light の table + approx fallback。
- `cpui_host.rs`：`ThemeSnapshot` を保持し、テーマ変更時に再構築・再描画。
- `panel_view.rs`：NSView background を `ThemeSnapshot.background` に連動（`Theme::dark()` 直書きを廃止）。
- 更新契機：生成時・`AEGP_IsShown` ポーリングでの表示再開・低頻度ポーリング・手動 refresh（host-settings.md §2.2）。

**依存**：A0

**受入条件**
- `cargo test -p aepic-panel` 合格。
- 画面外描画で `background` が `ThemeSnapshot` と全フレーム・全サイズで一貫。
- テーマ変更のモック（native/script を差し替え）で再描画が確認できる。
- `#69` のラベルコントラスト試験が引き続き合格。

## Issue B：タイポグラフィ・見出し階層（template）

**目的**：見出し逆転を解消し、本文 13px/補助 11px の階層に整理。

**変更範囲**
- `template/src/ui.rs`：`heading()` の使い方を見直し、セクション見出しを `text_sm`+`muted_foreground`、画面主見出しを `text_base`+`MEDIUM` に。
- `template/src/catalog.rs`：同様。

**依存**：A（ThemeSnapshot 確定後）

**受入条件**
- 生成物の見出しが本文より大きくならない。
- 日本語長文での truncate/wrap が破綻しない（230pt 幅で確認）。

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

## Issue E：ボタン・入力・選択の ghost/CTA 整理（template catalog）

**目的**：塗り過多の解消、CTA 1 個化、幅の可変化。

**変更範囲**
- `catalog.rs`：`.primary()` の使用箇所を ghost に変更、CTA は確定操作のみ。
- select/slider/text_input の固定幅を `w_full`/`min_w` に。
- gap/padding を 4/8/12 に整理。

**依存**：A, B

**受入条件**
- 230/360/640pt で全コントロールが破綻しない。
- CTA ボタンが画面に 1 個以下。

## Issue F：アイコン・タブ・区切り（template）

**目的**：`tabs_underline` 新設、アイコン対応表の適用、区切り整理。

**変更範囲**
- `template/src/ui.rs`：nav を `tabs_underline` に、または新 component 追加。
- `template/src/catalog.rs`：操作に応じたアイコン適用（design-spec §3.2）。

**依存**：A, E

**受入条件**
- nav が AE パネルタブに近い下線型。
- アイコンが design-spec §3.2 の対応表に従う。

## Issue G：スクロールバー・行高・密度の実機計測と確定（調査）

**目的**：暫定値（行高 24px、本文 13px、padding 12px）を実機計測で確定。

**依存**：実機認定（#68 系）。それまでは暫定値で進める。

**受入条件**
- AE 標準パネルの行高・フォントサイズ・padding を実測し、暫定値との差を記録。
- 差があれば Issue A–F の値を更新。

## Issue H：CPUI upstream 貢献判断（調査）

**目的**：scrollbar 色・selected+hover・letter-spacing 等、CPUI に不足する機能の upstream issue 化。

**依存**：C, F

**受入条件**
- 不足機能の一覧と「aepic 側で回避可能か / upstream 必要か」の判定表。
- upstream issue を切る場合は cpui repo への issue 作成（権限確認後）。

## 依存グラフ

```
A0 (host settings) ── A (dynamic theme) ──┬── B (type)
                                        ├── C (states) ──┐
                                        ├── D (labels) ──┼── F (icons/tabs)
                                        └── E (buttons/layout) ──┘
G (実機計測) は A0–F と並行、結果で table/fallback 値を更新
H (CPUI upstream) は C/F の後
```

## 推奨リリース対象

- **v0.4.0 API 系列（#72/#74）とは独立**。#75 は UI/UX 改善であり、公開 API の破壊的変更を伴わない。
- A–F は生成テンプレートとパネルテーマの変更で、`aepic new` の出力が変わる。既存生成物への影響はテンプレート更新時のみ。
- **推奨：v0.4.0 または v0.5.0 の対象**。v0.3.0 固定候補 `b4e3729` には含めない。A0 は aepic-core/aepic-sys の新規 suite バインディングを含むため、公開 API 面の影響評価が必要（`HostSettings` を公開するか内部に留めるかは Issue 化時に決定）。
- G の実機計測が済むまでは暫定値で実装し、計測後に微調整する二段階を推奨。
