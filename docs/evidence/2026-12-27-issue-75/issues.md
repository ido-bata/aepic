# #75 実装 Issue 分解案

依存関係と受入条件のたたき台。Issue 化は #75 の設計承認後に行う。番号は仮。実機でしか確定できない事実は [verification-plan.md](verification-plan.md) に集約し、各 Issue の受入条件は「モック/単体試験で確定できる範囲」と「実機検証待ちの範囲」を分離する。

## Issue A0：ホスト設定取得プリミティブ（aepic-sys + aepic-core）

**目的**：AE ホストの現在値を取得する**生の経路と解決ロジック**を実装する。`ThemeSnapshot` 型と解決ロジックは aepic-core に置き（AE ホスト値の解釈は core の責務）、aepic-panel はそれを `Theme` に写して公開する（design-spec §8.1–8.2）。Darkest 固定は撤回済み。

**変更範囲**
- `aepic-sys`：実 SDK は `build.rs` の GeneralPlug 経由の宣言を使用し、SDK なし shim は局所検証に必要な最小宣言に限定。第一候補は `"PF AE App Suite"` と `kPFAppSuiteVersion4=6`、対応する `PFAppSuite4`。名前付き getter/enum のみ使い、shim の合格を実 SDK の ABI・利用可能性の証明としない。Adobe ヘッダは同梱しない。
- `aepic-core/src/ae.rs`：テーマ経路から Suite 4 を任意取得。必須 12 suite に加えない。成功 handle は `Ae` だけが保持し `Drop` で対応する `ReleaseSuite` を一度呼ぶ（host-settings.md §2.5）。
- `crates/aepic-core/src/host_settings.rs`（新設）：`ThemeSnapshot`（解決済みトークン一式、純粋データ型）・`HostSettingsState`・取得プリミティブ（`RawHostColors`/`RawHostFont`/`HostThemeName`/`UseReducedContrast`）・script feature detection・**解決ロジック**（優先順位・fallback・table 選択、host-settings.md §2.1/§2.6）。
- script 経路：`execute_script` で各メソッドを独立に feature detection する。Reduced Contrast は `Option<bool>`、取得不能は `None`。初回全失敗でも完全な代替値を返し、経過時計による再試行で回復可能とする。

**依存**：なし（最初）

**受入条件**
- `cargo test -p aepic-core` 合格。suite 取得失敗・script 失敗・未知テーマ名の各フォールバックを単体試験で確認（C3–C6, C12, C13, C16 の mock）。
- `HostSettings` 状態機械（`Uninit`/`Resolving`/`Resolved`/`Stale`/`Degraded`）の遷移を単体試験で検証（host-settings.md §2.5）。
- 実機での取得成功は認定後（verification-plan.md V1–V8）。

## Issue A：動的テーマ基盤・公開 API（aepic-panel）

**目的**：`ThemeSnapshot`（aepic-core）から `Theme` を構築する単一 SoT を作り、ホスト設定に追従する。design-spec §8.2 の公開 API を実装する。

**変更範囲**
- `aepic-panel/src/host_settings.rs`：生成 `PanelApp` が所有する公開ラッパー。`Default` の完全な代替値、`resolve(&Ae)`、`refresh(&Ae, match_name)`、`request_refresh()`、読み取り API（design-spec §8.1）。
- `cpui_host.rs`：`new_themed(app, w, h, scale, initial_theme, prepare_theme)` を追加。`Fn(&mut A) -> Option<Theme>` で描画前に snapshot と Theme を確定し、`App::ui` では差し替えない。`None` は終了。
- `panel_view.rs`：`PanelBackend::theme_background` の既定は `None`。opt-in では install の初期背景、以後は同じフレームの画像・背景を組で提示する（design-spec §8.2）。
- `plugin_macro.rs`：`theme: (initial, prepare)` の指定がある場合だけ `new_themed` と寿命チェックを接続する（design-spec §8.2）。既存 `plugin!`、`CpuiHost::new`、旧バックエンドの背景は互換。生成 `src/lib.rs` と `PanelApp` の接続まで A に含め、無修正生成物の初回から適用する。
- 既存 400ms wake を使用し、描画前の native 2 秒／script 30 秒・観測した再表示・手動要求で更新する。idle hook は追加せず、パネル破棄・プラグイン終了後は取得を停止する（host-settings.md §2.2–2.5）。
- lib.rs：`pub mod host_settings` 追加、`HostSettings`/`HostSettingsState`/`ThemeSnapshot` を re-export。

**依存**：A0

**受入条件**
- `cargo test -p aepic-panel` 合格。
- 画面外描画で `background` が `ThemeSnapshot` と全フレーム・全サイズで一貫。
- C19/C20：旧マクロと無修正生成物を型検査し、描画前の差替・再入・描画中の更新要求・ラベル表示表だけの変更で画素と rect の対応を確認する。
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

**目的**：ラベルを参照色＋番号で表示し、チップの状態を分化する。V2 確認前の `LABEL_*` 取得値は照合用に限定する。

**変更範囲**
- `template/src/logic.rs`（または相当）：チップに描画中の snapshot の参照表（欠落時 approx）を渡す。別の設定読込や palette を持たない。
- `template/src/ui.rs`：チップ 30→24px、active ring 追加、hover≠active。
- 番号文字色の自動コントラスト選択を追加（AE 色はくすんでいるため白文字が読めない色がある）。

**依存**：A, C

**受入条件**
- 17 色全てで番号が 4.5:1 以上（#69 の試験を拡張）。
- hover と active が視覚的に異なる。
- `ui::label_chip` が design-spec §8.3 のシグネチャで提供され、`HostSettings` の `label_chip[i]` を参照する。
- C9/C15：native の色が取れても、参照色＋番号を維持する。C20：editable 時のチップ押下一回で `apply_label(id)` を実行し、None（0）も同一経路。ロック除外・未選択不変・一括 Undo を維持する。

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
- A の opt-in 接続を使い、Labels と Components を描画してもテーマ取得・描画規則を重複実装しない。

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
