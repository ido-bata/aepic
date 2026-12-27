# #75 デザイン仕様（AE 標準パネル適合）

対象：`aepic new` が生成する既定 UI（ui.rs + catalog.rs）と、それを構成する aepic-panel/CPUI のテーマ層。値の根拠は [ae-reference.md](ae-reference.md)。**暫定値**は実機計測で再評価するもの。

> **改訂（再監査対応）**：本書の固定色値は「dark 基準の参考値」であり、既定テーマは **ホスト解決を第一の情報源** とする動的トークン基盤に変更した。解決優先順位・更新契機・反証条件は [host-settings.md](host-settings.md) が正本。以下の値は「script/native が使えない場合の approx fallback」および「dark テーマ時の期待値」として読むこと。

## 1. デザイントークン

### 1.1 色（動的解決。以下は dark 基準の参考値）

解決順序: ユーザー上書き → native `PF_AppGetColor` → script テーマ名→table → approx fallback。詳細は host-settings.md §2。

| token | dark 参考値 | darkest 参考値 | AE/Spectrum 対応 | 現行からの変更 |
| --- | --- | --- | --- | --- |
| `background` | `#333333` | `#1f1f1f` | PANEL_BACKGROUND_COLOR | `#18181b` → ホスト解決値 |
| `foreground` | `#e3e3e3` | `#c7c7c7` | BODY_TEXT_COLOR | `#f4f4f5` → ホスト解決値 |
| `surface` | card `#262626` / popover `#2e2e2e` | `#262626`/`#2e2e2e` | CARD/POPOVER 系の持ち上げ面 | `#1f1f23` → ホスト解決値 |
| `muted` | `#383838` 系 | `#2b2b2b` | ホバー面（白 7–8% 相当） | `#27272a` → ホスト解決値 |
| `muted_foreground` | secondary `#bababa` / placeholder `#8f8f8f` | `#a3a3a3` / `#7d7d7d` | SECONDARY/PLACEHOLDER 系 | `#a1a1aa` → ホスト解決値 |
| `border` | `#3d3d3d` | `#2b2b2b` | TABS_RULE / 微細区切り | `#2e2e33` → ホスト解決値 |
| `border_strong` | `#4a4a4a` | `#383838` | TEXTFIELD_BORDER 系 | `#46464e` → ホスト解決値 |
| `accent` | `#1573e6` | `#1573e6` | BUTTON_CTA / FOCUS_RING | `#3b82f6` → `#1573e6` |
| `accent_hover` / `accent_active` | `with_accent` で導出 | 同 | — | 既存機構を維持 |
| `secondary` | `#333337` 系 | `#2e2e2e` | ghost ボタン地 | `#333337` → ホスト解決値 |
| `secondary_foreground` | `#e3e3e3` | `#c7c7c7` | BUTTON_PRIMARY_TEXT | 維持 |
| `selection` | `#378df0` @15% | `#267eeb` @20% | ALIAS_HIGHLIGHT_SELECTED | `accent@0.38` → テーマ別ティント |
| `selected_hover`（新規） | `#378df0` @25% | `#267eeb` @30% | ALIAS_HIGHLIGHT_SELECTED_HOVER | 新設（widget 側で合成） |
| `ring` | `#1573e6`/`#267eeb` | `#1573e6` | TABS_FOCUS_RING | `accent@0.4` → 実色 2px 相当 |
| `danger` | `#e34950` | `#d63840` | STATUSLIGHT_NEGATIVE | `#ef4444` → テーマ別値 |
| `warning`（新規） | `#e68619` | `#d97c11` | STATUSLIGHT_NOTICE | 新設 |
| `success`（新規） | `#2e9e79` | `#278f6c` | STATUSLIGHT_POSITIVE | 新設 |
| `info`（新規・任意） | `#267eeb` | `#1573e6` | STATUSLIGHT_INFO | accent と近似。省略可 |

注意：

- `foreground`/`muted_foreground` はテーマで変わる。**コントラストはテーマごとに再計算**する（dark では `#e3e3e3` on `#333` ≈ 9:1、darkest では `#c7c7c7` on `#1f1f1f` ≈ 9:1）。`muted_foreground` は 11px 補助文字で 4.5:1 を下回らないことをテーマ別に検証する。
- accent `#1573e6` on `#333333` は約 3.4:1、on `#1f1f1f` は約 3.6:1。白文字 on accent は約 4.0:1。**通常操作は ghost に寄せ、CTA 面積を最小化**するのが AE 的。
- native `PF_AppGetColor` が返す値と table 値が矛盾する場合の優先順位は host-settings.md §2.1 に従う（色・フォントは native 優先、Spectrum 固有は table 優先）。

### 1.2 タイポグラフィ

| token | 値 | 根拠 |
| --- | --- | --- |
| font family | `PF_GetFontStyleSheet` で名前取得を試行するが、**CPUI 0.1.4 では透過 Offscreen に FontSet を渡せず適用 blocked**（§5）。`ThemeSnapshot.font_family` に記録のみ。実描画はプラットフォームフォント | host-settings.md §1.2。upstream API 追加待ち（Issue H） |
| `font_size_base` | **13px 維持**（暫定。`PF_GetFontStyleSheet` の size が UI スケールを反映するか未確認。実機計測で再評価） | AE パネルは高密度 |
| `font_size_sm` | 11px 維持 | Spectrum DETAIL 11px と一致 |
| `font_size_lg` | 15px（17→15 に縮小、暫定） | 見出し過大の是正 |
| heading weight | `FontWeight::SEMIBOLD` → `MEDIUM` または `SEMIBOLD` だがサイズを sm に | Spectrum SUBHEADING は 700/11px |
| letter_spacing（見出し） | なし → +0.02em 相当（CPUI が letter-spacing 非対応なら省略） | Spectrum の小見出しは tracking 広め |

### 1.3 寸法

| token | 現行 | 提案 | 根拠 |
| --- | --- | --- | --- |
| `control_height_sm/md/lg` | 24/32/40 | **24/32/40 維持** | Spectrum 標準 32px と一致 |
| `row_height` | 28 | **24**（暫定。実機計測で 24/28/32 確定） | catalog list の実使用値・高密度 |
| `spacing` | 8 | 8 維持 | — |
| `radius_sm/md/lg` | 4/6/10 | **2/4/4** | Spectrum: checkbox 2px、ボタン/入力/カード 4px。10px は AE に存在しない |
| panel padding | `p(10)` | `p(12)` に統一（暫定） | gap リズム整理 |
| section gap | `gap(14)` 混在 | `gap(8)`/`gap(12)` の 2 段に整理 | — |

### 1.4 ラベル色（ホスト解決）

現行 Tailwind 系 → `PF_App_Color_LABEL_0..16`（実ユーザー値）→ AE 既定 16 色 table → approx。**番号表示と 4.5:1 コントラスト制約（#69）は維持**。色値はチップ地であり文字色ではないため、コントラストは「番号文字 vs チップ地」で再計算する（AE 既定色はくすんでいるため、白文字 11px では 4.5:1 を割る色が出る可能性 → 番号文字色を `foreground` または暗色に自動選択するロジックを仕様化）。

## 2. コンポーネント仕様

### 2.1 パネル骨格

```
┌─ Panel ─────────────────────────┐
│ Header: [icon?] Title      […]  │  高さ ~24–28px、border-bottom 1px #2b2b2b
├─────────────────────────────────┤
│ Nav（機能切替）                  │  下線タブ型 or pill（下記）
├─────────────────────────────────┤
│ Content (scroll)                │  padding 12px、gap 8/12
└─────────────────────────────────┘
```

- **Header**：AE パネルのタイトルバーは OS ドックが描くため、aepic パネル内に独自ヘッダを置くかは設計判断。現行 ui.rs はヘッダなしで即コンテンツ。**提案：ヘッダは置かない**（AE のフローティングパネル内側に二重タイトルを作らない）。パネル名は AE 側のタブ名に委ねる。
- **Nav**：Labels/Components の切替は AE 標準に対応物なし → **拡張**。表現は Spectrum TABS compact（高 32px・下線ルール・選択はアクセント下線）を模した `tabs_underline()` コンポーネントを新設。pill 型 `segmented()` は catalog の小規模切替用に残す。

### 2.2 見出し

- パネル内セクション見出し：`text_sm`(11px) + `muted_foreground` + uppercase 相当（CSS 的には small-caps 不可なので letter-spacing かそのまま）。**Semibold 大文字の「SECTION TITLE」は使わない**。
- 画面主見出し（「Layer Labels」等）：`text_base`(13px) + `foreground` + `MEDIUM` weight。17px は廃止。

### 2.3 リスト行

- 行高 24px（暫定）、padding-x 8px、hover `#2b2b2b`、選択 `#267eeb@20%`、選択+hover `#267eeb@30%`。
- テキストは `truncate()`、補助情報は `muted_foreground`。
- チェックボックス列・アイコン列は 20px 固定。

### 2.4 ラベルチップ

- サイズ **24×24px**（30→24）、角丸 4px（6→4）、番号 11px central。
- 状態：
  - normal：チップ地=ラベル色、文字=自動コントラスト色
  - hover：`border_strong` 枠 or 明度+8%
  - **active（適用中）**：`accent` 2px リング + それ以外は変えない → hover と明確に区別
  - disabled：opacity 0.5
- 選択中ラベルのリング色は accent `#1573e6`。

### 2.5 ボタン

| 種別 | 地 | 枠 | 文字 | 用途 |
| --- | --- | --- | --- | --- |
| default（ghost） | transparent/surface | `border_strong` 1px | `foreground` | 通常操作（Apply, Reset, Clear） |
| primary（CTA） | `accent` | なし | `#ffffff` | 確定・生成・送信など**結果が確定する操作のみ** |
| danger | transparent | `danger` 1px | `danger` | 破壊的操作（Clear all 等） |
| disabled | — | — | — | opacity 0.5 |

- 高さ 32px（md）、角丸 4px、padding-x 12px、文字 13px。
- **現行の `.primary()` 多用を改め、CTA は 1 画面 1 個まで**をガイドライン化。

### 2.6 入力

- text_input：高さ 32px、地 `#262626`（inset）、枠 `border_strong` 1px、角丸 4px、padding-x 8–12px、フォーカス時枠 `accent` 2px。
- number_input：同上 + スピナー（CPUI 標準）。
- select：高さ 32px、ポップアップ地 `surface`、項目高 24–32px。
- placeholder：`muted_foreground`。

### 2.7 チェックボックス/スイッチ/ラジオ

- チェックボックス：ボックス 14px・角丸 2px・枠 2px `border_strong`、チェック `foreground`。
- スイッチ：トラック `#383838`、ハンドル `#1a1a1a`+枠、ON 時 accent。
- ラジオ：同系。
- ラベル文字は `foreground`、説明は `muted_foreground`。

### 2.8 スライダー

- トラック高 2px `#383838`、ハンドル 16px `foreground`、値表示 `text_sm` `muted_foreground`。
- 幅は可変（`w_full` or `min_w(100)`）。

### 2.9 タブ・区切り

- `tabs_underline()`：項目 `text_sm`、padding-y 6px、下線 2px `border`、選択項目は下線 `accent` + 文字 `foreground`、非選択 `muted_foreground`。
- セクション区切り：`border` 1px 横線 or `gap(12)` のみ。過剰な divider は置かない。

### 2.10 スクロールバー

- CPUI 既定の細いオーバーレイ型を維持。色は `muted`/`border_strong` 系。**CPUI が色を公開しているかは境界分析で確認**。

### 2.11 ツールチップ/トースト

- ツールチップ：地 `#737373`、文字 `#ffffff`、角丸 4px、文字 12px（Spectrum TOOLTIP）。CPUI tooltip が色を公開するか確認。
- トースト：地 `surface`、左に 2px semantic カラールール、文字 `foreground`。

## 3. アイコン仕様

### 3.1 原則

- **文字優先**。アイコンのみのボタンは「意味が AE 標準で一意」の操作に限定。
- cpui-icons（Lucide 系）から選択。**Adobe アセットは複製しない**。
- サイズ 18px（Spectrum ICON_SIZE）を基準、行内では 14–16px。
- stroke 1.5–2px（Lucide 既定に近い）、状態色は foreground/muted_foreground/danger。

### 3.2 操作→アイコン対応表（生成物で使うもの）

| 操作 | アイコン | 根拠 |
| --- | --- | --- |
| 追加/作成 | `Plus` | AE/Spectrum 標準の追加記号 |
| 解除/削除 | `X` または `Minus` | 解除は Minus、削除は X/Trash。文脈で使い分け |
| リセット | `RotateCcw` | 「元に戻す」ではなく「初期値に戻す」 |
| ロック | `Lock`/`Unlock` | AE の目アイコン（表示切替）とは別物。ロックは Lock |
| 展開/折畳 | `ChevronDown`/`ChevronRight` | disclosure の標準 |
| 確定/送信 | `Check` | CTA ボタン内 |
| 警告 | `AlertTriangle` | warning 状態 |
| エラー | `AlertCircle`/`XCircle` | failure 状態 |
| コピー | `Copy` | — |
| 外部/リンク | `ExternalLink` | — |

### 3.3 使わないもの

- 意味が曖昧な操作（「魔法の杖」系、独自比喩）
- テキストで十分な操作にアイコンを付けない
- AE に対応物がない独自アイコンを標準部品にしない

## 4. レイアウト・インタラクション

### 4.1 密度とリズム

- gap は **4 / 8 / 12** の 3 段のみ。14 以上の gap は section 間のみに限定。
- padding は **8 / 12** の 2 段。
- 1 画面の「primary CTA」は 1 個まで。

### 4.2 テキスト処理

| 要素 | 方針 |
| --- | --- |
| ボタンラベル | truncate（狭幅時） |
| リスト行 | truncate + tooltip で全文 |
| 説明文・ヒント | wrap（`text_sm` `muted_foreground`） |
| 数値 | 右寄せ or 固定幅、tabular-nums があれば使用 |
| 日本語 | break-all ではなく word-wrap + truncate 優先。長い日本語は tooltip |

### 4.3 状態遷移

- hover/press/selected/disabled/focus の色は §1.1 のトークンに従う。
- **selected と hovered は別レイヤー**：選択面（青 20%）の上に hover 面（白 8%）を重ねる。CPUI が合成をサポートしない場合は widget 側で `selected_hover` トークンを使う（境界分析参照）。
- disabled は opacity 0.5 + `muted_foreground`、hover/press 無効。
- locked（AE の鍵）は aepic 標準部品に無い → catalog の拡張例としてのみ。

### 4.4 入力コミット/キャンセル

- text_input：Enter=commit、Escape=cancel、blur=commit（AE のテキストフィールド挙動に合わせる）。CPUI text_input の既定を確認。
- number_input：Enter=commit、上下キー=±1、Escape=cancel。
- スライダー：ドラッグ中は値表示更新、リリースで commit。ホイールで ±1。

### 4.5 キーボード・スクロール

- Tab 順：視覚順に一致。focus ring は accent 2px。
- 矢印キー：リスト/テーブル内での移動は CPUI 既定に従う。
- ホイール：スクロールは自然スクロール（macOS）。パネル内での ctrl+ホイールズーム等は行わない。
- **AE のショートカットを奪わない**：aepic パネル内でグローバルショートカット（Cmd+Z 等）を再定義しない。Cmd+Z は aepic-panel の既存 Undo 経路を維持。

### 4.6 リサイズ

- パネル幅 230/360/640pt で全要素が破綻しないこと。
- 固定幅（`w140` 等）は `w_full` or `min_w`+`max_w` に変更。
- 画像・グリッドは可変。

## 5. CPUI 能力境界（`cpui 0.1.4` + `cpui-render 0.1.4` ソース確認済み）

`~/.cargo/registry/src/*/cpui-0.1.4/` の実装を精査した結果。**「未確認」項目は全て解消済み**。

| 項目 | CPUI で可能か | 根拠（実測） |
| --- | --- | --- |
| 状態別スタイル | **可能**。`Container::hover/active/focus_within` が `Look` diff として宣言的に適用 | `ui/container.rs` |
| selected+hover 合成 | **widget 側実装が必要**。`ui/table.rs:826-834` は `on ? accent.alpha(0.14) : muted.alpha(hover)` の排他合成で、selected+hover の第 3 状態は存在しない。独自行描画で `bg(selection)` + 条件付き hover 合成が必要 | `ui/table.rs:826-834` |
| Theme カラー | **可能**。`background`〜`selection` の全色フィールド + `font_size/font_size_sm/font_size_heading/font_size_title` + `radius_*/control_height_*/row_height/spacing/motion/disabled_opacity` が公開（`theme.rs:26-116`）。`Theme` は `Copy` で `PartialEq` あり、毎フレーム比較が安い | `theme.rs` |
| 実行時テーマ差替 | **可能**。`Context::set_theme(Theme)`/`set_themes(light,dark)` が公開（`context/settings.rs:36-56`）。`resolve_theme` が `settle=true` を立てて再描画を予約し、`theme.motion>0` なら色をフェード遷移させる（同:278-330）。`CpuiHost::frame` 内で `ctx.set_theme` を呼ぶ設計で自動反映できる | `context/settings.rs` |
| `with_accent` 導出 | accent 変更時に hover/active/ring/selection/foreground を自動導出 | `theme.rs` |
| text_scale | `with_text_scale`/`with_font_size`/`Theme::text_size` で UI スケール連動の土台あり | `theme.rs` |
| tooltip 色 | `theme.tooltip`/`tooltip_foreground` が公開。Spectrum 値（`#737373`/`#ffffff`）に合わせられる | `theme.rs:76-78` |
| scrollbar 色 | **不可（テーマフィールドなし）**。`ui/scroll.rs:296-304` が `theme.foreground.alpha(strength*alpha)` を内部導出（strength=hovered/pressed で 0.5、通常 0.3）。色の設定経路が無い → aepic 側カスタム scroll で対応するか upstream へ要望 | `ui/scroll.rs:286-310` |
| アイコン | `ui.icon(IconName)` + `IconName::ALL`（Lucide 系）で描画可能 | `ui/icon.rs` |
| フォント | **blocked（CPUI 境界）**。テキスト側は `Element<Text>::font(FontKind)` と `FontSet::add(FontStack)`→`FontKind::Custom(u8)` が存在（`ui/text.rs:377`、`cpui-render/src/text/font.rs:238-240`）が、**透過 Offscreen に FontSet を渡す公開 API が無い**：`Offscreen::with_fonts` は `#[doc(hidden)]` で背景が不透明白固定（`offscreen.rs:170-184`）、`set_transparent` は pub(crate)、`new_transparent` に fonts 版が無い。→ AE フォント名は `ThemeSnapshot` に記録のみ、描画はプラットフォームフォント。upstream で `new_transparent_with_fonts` 相当が必要 | `offscreen.rs:105,170-184`、`font.rs` |
| letter-spacing | **なし**。`cpui-0.1.4/src` 全体に letter-spacing/tracking の該当フィールド無し（`TextSpec` は `font`/`color`/`line_height`/`align`/`wrap` 等のみ、`ui.rs:195-208`）。省略して AE 差分として記録 | `ui.rs:195-208` |
| ボタン variant | **可能**。`ui.button()` → `Element<Button>` に `.ghost()/.outline()/.danger()/.link()/.primary()/.small()/.large()` があり、`ButtonVariant::{Primary,Secondary,Outline,Ghost,Danger,Link}` はテーマトークンから描画される。`ui::ghost_button` 等は薄いラッパーで実装可能 | `ui/button.rs:29-43,131-180` |
| テキスト装飾 | `ui.text()/.heading()/.title()` → `Element<Text>` に `.text_size()/.text_sm()/.line_height()/.text_color()/.muted()/.font_weight()/.italic()/.mono()/.font(FontKind)/.truncate()/.line_clamp()` | `ui/text.rs:43-474` |

**境界の結論（確定版）**：

- **aepic 側で完結**：色・寸法・角丸・状態色・tooltip・テーマ実行時差替・ボタン variant・テキスト装飾。`Theme` 上書き + `Container` 状態フック + `Context::set_theme` で実現可能。
- **widget 側実装で対応**：selected+hover の第 3 状態（`ui/table.rs` は排他合成のため独自行が必要）、scrollbar 色（`ui/scroll.rs` が内部導出のため独自 scroll が必要）。
- **CPUI upstream が必要**：透過 Offscreen + カスタムフォント（AE フォント適用の前提）、letter-spacing、scrollbar 色のテーマ公開、table/list の selected+hover 組込み。
- **保証しない**：`Offscreen::with_fonts` は doc(hidden) であり、aepic が依存してはいけない。

## 5.5 CPUI 0.1.4 で使える宣言的 API（実装の前提）

```rust
// 状態別ルック（container.rs）
ui.row().hover(|s| s.bg(t.muted))
      .active(|s| s.bg(t.muted))
      .focus_within(|s| s.ring(2, t.ring))
      .children(|ui| { ... });

// カード・バッジ・スケルトン等のプリミティブ
ui.card()           // surface 地 + border + radius_lg
ui.skeleton()       // loading 表現
ui.icon(IconName)   // アイコン

// テキスト
ui.text(...).text_sm().muted().text_size(..).line_height(..)
```

→ 生成テンプレートはこれらを使い、「Theme トークン + container 状態フック」で AE 的な状態表現を組み立てる。widget 個別の色分岐を増やさない設計にする。

## 6. 生成物への反映方針

- `aepic-core` に `ThemeSnapshot`（解決済みトークンの純粋データ型）と解決ロジックを置く（AE ホスト値の解釈は core の責務）。`Ae` が `PF AE App Suite` の acquire/release を既存 `Drop` と一体で管理する。`aepic-panel` に `HostSettings` の公開ラッパーを追加するが、**所有者は生成アプリ（`PanelApp`）**：`PanelApp::new(refcon)` が `PluginState::from_global_refcon` → `state.ae()` で `&Ae` を得て `HostSettings::resolve(&ae)` を呼ぶ。`CpuiHost` は `&Ae` を見ないため `HostSettings` を直接受け取らず、`Fn(&A)->Theme` の theme source で `App` の `host_theme()` を毎フレーム参照する（§8.2）。公開 API の詳細は §8。`ThemeSnapshot` の解決順序・更新契機・状態機械は host-settings.md §2 が正本。
- `panel_view.rs`：NSView background を `ThemeSnapshot.background` に連動（`Theme::dark()`/`#18181b` 直書きを廃止）。`PanelBackend` に `theme_background()` を追加し、install 時と frame 後の差分で layer 色を更新する。
- `ui.rs`：見出し階層を修正、nav を `tabs_underline` に、ラベルチップを 24px+active ring に。
- `catalog.rs`：gap/padding を 4/8/12 に整理、ボタンを ghost/CTA に分離、select 幅を可変に、slider 幅を `w_full` に。
- ラベル色：`PF_App_Color_LABEL_*` が取得できれば実ユーザー値を使用。取得不可時は AE 既定 16 色 table → approx。番号表示とコントラスト維持（#69 制約）。
- 既存テスト（widget_rects 等）の rect キーは維持しつつ、サイズ期待値を更新。

## 7. 未決事項（user/実機判断が必要）

1. **`PF_AppGetColor` の Spectrum 追従** — native 色が新テーマに追従するかレガシー値を返すかは未検証。実機で dark/darkest を切替えて確認が必要。
2. **`PF_App_Color_LABEL_*` のカスタム対応** — ユーザーがラベル色を変えたとき native が新色を返すか未検証。
3. **`PF_GetFontStyleSheet` の size と UI スケール** — フォントサイズが AE の UI 倍率を反映するか未確認。
4. **`app.getAppTheme()` の ExtendScript min version** — AE Engineering 回答は AE 25.0 追加、UXP docs は 27.0。feature detection で対応するが正確な版は未確認。
5. **AE UI スケールがパネルに効くか** — ドッキングパネルのポイントサイズ・フォントへの影響は未検証。
6. **本文 13px vs Spectrum 14px** — 暫定 13px。`PF_GetFontStyleSheet` の実測値が取れれば再評価。
7. **AE フォントの適用** — `PF_GetFontStyleSheet` で名前取得は可能だが、CPUI 0.1.4 では透過 Offscreen に FontSet を渡せず適用は blocked（§5）。upstream API 追加後に、権利・容量・fontdb 解決可否を再検討する。現時点ではプラットフォームフォントで確定。

## 8. 開発者向け公開 API 案と Starter 使用例

「開発者が個別に AE の外観設定や描画規則を実装しなくてよい」ことをフレームワークの提供価値とするための公開面。**実際の呼出経路に基づく確定形**を以下に定義する（監査条件: 実ソースと照合済み）。

### 8.0 実際の呼出経路（設計の前提となる事実）

```
plugin! macro (plugin_macro.rs)
  └─ create_panel_hook (AE メインスレッド)
       └─ create_panel_hook_inner(refcon_p = PluginState*, container, ...)
            ├─ <$app>::new(refcon_p as AEGP_GlobalRefcon)   // PanelApp::new
            │     └─ PluginState::from_global_refcon → state.ae() → &Ae
            │           └─ HostSettings::resolve(&ae)      // ★ここで動的テーマ解決
            └─ CpuiHost::new(app, w, h, 1.0)
                  └─ Context::new(Theme)                    // ★Theme をここで注入
            └─ install_panel(container, backend)
                  └─ NSView layer.backgroundColor           // ★ThemeSnapshot.background
```

- `refcon_p`（`AEGP_CreatePanelRefcon`）は `entry_point_inner` が `state_ptr`（`PluginState`）を登録したもの（`plugin.rs:277-281`）。現行 `<$app>::new` はこれを `AEGP_GlobalRefcon` として受け取り `PanelApp::state()` で `PluginState::from_global_refcon` している（`ui.rs:95-115`）。**つまり `PanelApp::new` は既に `&Ae` に到達できる** — HostSettings の解決場所はここで確定。
- `CpuiHost::new` は `Context::new(Theme::dark())` を内部で呼ぶ（`cpui_host.rs:91`）。`App::ui` のシグネチャは `fn ui(&mut self, ui: &mut Ui<'_>)` で `Context` を受け取らないため、**アプリ側から `ctx.set_theme` は呼べない**。テーマの Context への反映は `CpuiHost::frame` 側で行う必要がある。
- `PanelBackend::frame()` → `CpuiHost::frame()` → `ctx.frame(target, &mut app)`（`cpui_host.rs:230-263`）。`App` は `PanelBackend` にムーブされて所有される。

### 8.1 取得層：`aepic_panel::host_settings`（新設、public）

`ThemeSnapshot`/`HostSettingsState` の型と解決ロジックは `aepic-core::host_settings`（AE ホスト値の解釈は core の責務）。`aepic-panel::host_settings` はそれを公開ラッパーとして再エクスポートし、`cpui::Theme` への変換を提供する。

```rust
/// AE ホストの外観設定を解決したスナップショット。
/// 全トークンが必ず値を持つ（fallback まで降りて確定）。
/// host-settings.md §2.5 の状態機械に従い atomic に差し替わる。
/// 定義は aepic-core。ここでは再エクスポート。
pub struct ThemeSnapshot { /* colors, typography, dimensions, labels, font_family */ }

/// ホスト設定の取得・解決層。suite/script の生存期間は持たない
/// （suite は `Ae` が所有、script は呼出ごとに完結）。
/// `&Ae` を引数に取るメソッドで都度借用する。
pub struct HostSettings { /* ThemeSnapshot, state, 前回 native 値（差分検出用） */ }

impl HostSettings {
    /// `ae`: `PluginState::ae()` で得た `&Ae`（AE メインスレッド上で呼ぶ）。
    /// 初回解決。`PanelApp::new` 内で呼ぶ。
    pub fn resolve(&mut self, ae: &Ae);
    /// 表示再開・ポーリング契機での再解決（差分があれば Snapshot 差替）。
    pub fn refresh(&mut self, ae: &Ae);
    /// 現在のスナップショット（常に完全）。
    pub fn snapshot(&self) -> &ThemeSnapshot;
    /// 現在の状態（Uninit/Resolving/Resolved/Stale/Degraded）。診断用。
    pub fn state(&self) -> HostSettingsState;
    /// `ThemeSnapshot` → `cpui::Theme` への変換（色・font_size*・radius*・
    /// control_height*・row_height・spacing を写す。motion は 0 で即時切替）。
    pub fn cpui_theme(&self) -> cpui::Theme;
}
```

- **所有者は生成アプリ（`PanelApp`）**。`HostSettings` は `PanelApp` のフィールドとして保持され、`PanelApp::new` で `PluginState::from_global_refcon(self.refcon).ae()` を経て `resolve` される。`CpuiHost` は `HostSettings` を所有しない（`&Ae` に到達できないため）。
- **suite の所有者は `Ae`**。`Ae::acquire_suite("PF AE App Suite", 6)`（v4）で取得し、既存 `Ae::drop` の `ReleaseSuite` 列に追加して一体解放（host-settings.md §2.5）。
- **公開する理由**: 開発者が「自分のコンポーネントでホスト色を使いたい」場合に、AE 設定の再実装をさせない。`snapshot().colors.background` のように解決済み値を読むだけでよい。
- **隠すもの**: suite handle・ExtendScript 呼出・状態機械の内部・ポーリング cadence。開発者は `host_theme()` を実装するだけで、取得タイミング・フォールバックはフレームワークが管理する。

### 8.2 テーマ層：`CpuiHost` への統合

`CpuiHost` は `HostSettings` を直接受け取らず、**`Fn(&A) -> Theme` の theme source** を保持して毎フレーム `App` に問い合わせる。これにより `A: App` のジェネリック境界を維持したまま動的テーマを実現する。

```rust
impl<A: App> CpuiHost<A> {
    /// 既存: `Theme::dark()` 固定 → 残す（テスト・非 AE 用途）
    pub fn new(app: A, width: f32, height: f32, scale: f32) -> Result<Self, cpui::Error>;

    /// 新規: theme source から初期 Theme を取得し、毎フレーム差分を監視。
    /// `source` は `&A` を受け取り現在の `cpui::Theme` を返す。
    /// 生成アプリでは `|app| app.host_theme()` を渡す。
    pub fn new_themed<F>(
        app: A,
        width: f32,
        height: f32,
        scale: f32,
        source: F,
    ) -> Result<Self, cpui::Error>
    where
        F: Fn(&A) -> Theme + 'static;

    /// 現在の Theme（`ctx.theme()` のコピー）。
    pub fn theme(&self) -> Theme;
}
```

`frame()` の先頭で `let t = (self.theme_source)(&self.app); if t != *self.ctx.theme() { self.ctx.set_theme(t); }` を行う。`set_theme` → `resolve_theme` が `settle=true` を立てるため、差分があれば次フレームで自動的に再描画される（`context/settings.rs:278-306`）。

- `plugin_macro.rs` の生成コードを `CpuiHost::new_themed(app, w, h, 1.0, |a| a.host_theme())` に変更する。`host_theme()` は生成アプリが実装するメソッド（§8.4）。
- `panel_view.rs` の NSView background は `PanelBackend` に追加する `fn theme_background(&self) -> Option<(f64,f64,f64)>`（`CpuiHost` が `ctx.theme().background` を返す）を `install_panel` と frame 後に参照し、layer 色を更新する。
- 手動 refresh：開発者が `PanelApp::refresh_theme()` を呼ぶと `host_settings.refresh(ae)` が走り、`host_theme()` が新しい `Theme` を返す。次の `CpuiHost::frame` で自動的に `ctx.set_theme` される。**開発者が `cx.set_theme` を呼ぶ必要はない**。

### 8.3 コンポーネント層：生成テンプレートのヘルパー

生成物の `src/ui.rs`（または `src/components.rs`）に、AE 標準に沿ったコンポーネントを関数として提供する。**シグネチャは cpui 0.1.4 の実 API に合わせる**：`App::ui` は `&mut Ui` のみを受け取り `Window`/`Context` を取らないため、クリック処理は `Response::clicked()` を返して呼出側の `App::ui` で行う既存パターン（`ui.rs:302-314`）に従う。

```rust
// 提案する公開コンポーネント（生成テンプレート内、crate::ui or crate::components）
// すべて `ui.theme()`（= HostSettings 由来の Theme）を内部参照し、
// 色・サイズ・状態を引数に取らない。

/// ghost ボタン（通常操作）。`ui.button(label).ghost()` の薄いラッパー。
pub fn ghost_button(ui: &mut Ui, label: impl Display) -> Response;

/// CTA ボタン（確定操作のみ、1 画面 1 個まで）。`ui.button(label).primary()`。
pub fn cta_button(ui: &mut Ui, label: impl Display) -> Response;

/// danger ボタン（破壊的操作）。`ui.button(label).danger()`。
pub fn danger_button(ui: &mut Ui, label: impl Display) -> Response;

/// outline ボタン（枠あり副操作）。`ui.button(label).outline()`。
pub fn outline_button(ui: &mut Ui, label: impl Display) -> Response;

/// 下線タブ（AE パネルタブ風）。選択は accent 下線。
/// 返り値はクリックされた index（None = 変更なし）。
pub fn tabs_underline(ui: &mut Ui, items: &[&str], selected: usize) -> Option<usize>;

/// ラベルチップ。色は `host_settings.snapshot().label_chip[i]`、active は accent ring。
/// `label_id` は 0..=16。
pub fn label_chip(ui: &mut Ui, label_id: u8, active: bool) -> Response;

/// セクション見出し。`ui.text(title).text_sm().muted()` 相当。
pub fn section_heading(ui: &mut Ui, title: impl Display);

/// 画面主見出し。`ui.text(title).font_medium()` 相当（text_base + MEDIUM）。
pub fn screen_heading(ui: &mut Ui, title: impl Display);
```

- ボタン系は `ui.button()` の `ButtonVariant`（`Ghost`/`Primary`/`Danger`/`Outline`、`ui/button.rs:29-43`）をそのまま使う薄いラッパー。`Response::clicked()` で呼出側が状態を更新する既存パターンを維持。
- `tabs_underline` は `ui.row()` + 各項目を `Container::child` で下線ボーダー + `hover` フックで実装。選択項目は `border` 下線を `accent` に、非選択は `muted_foreground`。
- `label_chip` は `ui.canvas` または `div` で 24×24 の角丸矩形を描き、`active` 時に `ring(2, accent)`。ラベル色は `snapshot().label_chip[label_id]`、番号文字色はコントラスト自動選択（#69 制約）。
- これらは `ui.theme()`（= `ThemeSnapshot` 由来）を内部で参照し、開発者が色・サイズを指定する引数を持たない。

### 8.4 Starter 使用例：生成アプリでの実際の書き方

`aepic new` が生成するプロジェクトの `App::ui` で、開発者が AE 外観を意識せずに UI を書く例。**シグネチャは `fn ui(&mut self, ui: &mut Ui<'_>)`（`cpui::App` trait の実シグネチャ、`cpui-0.1.4/src/app.rs`）に合わせる**。

```rust
// 生成物 src/ui.rs（提案形）
impl App for PanelApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.maybe_refresh();           // AE 状態ポーリング（既存）
        self.maybe_refresh_theme();     // HostSettings ポーリング（新規・間引き済み）
        ui.request_repaint_after(POLL_INTERVAL);

        ui.column().w_fill().p_4().gap_3().children(|ui| {
            ui::screen_heading(ui, "Layer Labels");
            ui::section_heading(ui, "Select Labels");

            // ラベルチップ: 色はホスト解決値、active は ring で区別
            for id in 0..17u8 {
                let active = self.selected_label == Some(id);
                if ui::label_chip(ui, id, active).clicked() {
                    self.selected_label = Some(id);
                }
            }

            // 通常操作は ghost、確定操作だけ CTA
            if ui::ghost_button(ui, "Clear").clicked() {
                self.clear_labels();
            }
            if ui::cta_button(ui, "Apply").clicked() {
                self.apply_labels();
            }
        });
    }
}

impl PanelApp {
    /// `CpuiHost::new_themed` の theme source が呼ぶ。
    /// HostSettings のスナップショットが変わっていれば新しい Theme を返す。
    pub fn host_theme(&self) -> cpui::Theme {
        self.host_settings.cpui_theme()
    }

    /// 開発者向け手動 refresh（任意）。
    pub fn refresh_theme(&mut self) {
        let ae = self.state().ae();   // &Ae（PluginState 経由）
        self.host_settings.refresh(ae);
    }
}
```

- `PanelApp::new` で `self.host_settings.resolve(ae)` を呼び、`host_theme()` が常に現在の `Theme` を返す。`CpuiHost::new_themed` が `|app| app.host_theme()` を毎フレーム評価し、差分があれば `ctx.set_theme` で自動反映する。**開発者は `HostSettings`・`ThemeSnapshot`・`PFAppSuite`・ExtendScript の存在を意識しない**。
- `maybe_refresh_theme()` は `App::ui` 内で `POLL_INTERVAL` より長い cadence（例: 2–5 秒）で `host_settings.refresh(ae)` を呼ぶ。native 色の差分検出は `ThemeSnapshot` 内の前回値比較で行う。
- 追加コンポーネントを作る場合も、`ui.theme()` のトークンと `ui::` ヘルパーを使えば AE 外観に自動適合する。トークンを直接いじる必要がある場合のみ `host_settings.snapshot()` を読む。

### 8.5 公開 API の保証範囲

| API | 保証 | 保証しない |
| --- | --- | --- |
| `HostSettings::resolve/refresh/snapshot/state` | 全トークンが必ず値を持つ。状態機械に従う。fallback まで降りる。`&Ae` を借用するだけで suite を所有しない | native/script 値が AE の実値と一致すること（L4 未検証）。suite の acquire/release（`Ae` の責務） |
| `HostSettings::cpui_theme` | `ThemeSnapshot` → `cpui::Theme` の全フィールド写像。`motion=0` で即時切替 | フォントファミリの適用（CPUI 境界で blocked、§5） |
| `ThemeSnapshot` | 不変・完全・`Send` 可能（描画スレッドへ渡せる） | 個々の色値が「正しい」こと（fallback 値を含む） |
| `CpuiHost::new_themed`/`theme` | theme source を毎フレーム評価し、差分があれば `ctx.set_theme` で次フレームに反映。`A: App` ジェネリックを維持 | theme source が返す `Theme` の中身の正しさ（`host_theme()` の実装責務） |
| `PanelBackend::theme_background` | NSView layer 色を `ThemeSnapshot.background` に連動 | 初回 frame 前の一瞬（install_panel 時に既に設定済み） |
| `ui::ghost_button` 等 | AE 標準の状態表現・寸法・色に従う。`Response::clicked()` で既存パターンを維持 | 開発者が独自スタイルを上書きすること（`ButtonVariant`/`ui.theme()` を直接いじるか、コンポーネントを自作する） |
| `ui::label_chip` | ホスト解決のラベル色 + 番号 + active ring | ユーザーがカスタムしたラベル色の反映（V2 が「取れる」と確定するまで table 値） |

### 8.6 生成物への反映方針（§6 の補足）

- `aepic-core`：`ThemeSnapshot`/`HostSettingsState`/解決ロジック（`host_settings.rs`）+ `Ae::acquire_suite`/`Ae::drop` 拡張（`ae.rs`）。suite 名 `("PF AE App Suite", 6)`（v4）を定数化。
- `aepic-panel`：`host_settings.rs`（`HostSettings` 公開ラッパー）+ `cpui_host.rs`（`new_themed`/theme source/`theme()`）+ `panel_view.rs`（`theme_background()` + NSView layer 連動）+ `plugin_macro.rs`（`new_themed` 呼出に変更）。
- 生成テンプレート：`src/ui.rs`/`catalog.rs`/`logic.rs` に §8.3 のコンポーネントを実装。`PanelApp` に `host_settings: HostSettings` フィールドと `host_theme()`/`refresh_theme()`/`maybe_refresh_theme()` を追加。既存の `.primary()`/`.button()` の直書きをこれらに置き換える。
- `aepic new` の生成物は `HostSettings` を意識しない。`PanelApp::new` が内部で解決し、`host_theme()` が `Theme` を返し、`ui::` ヘルパーが `ui.theme()` を参照するだけ。
