# #75 デザイン仕様（AE 標準パネル適合）

対象：`aepic new` が生成する既定 UI（ui.rs + catalog.rs）と、それを構成する aepic-panel/CPUI のテーマ層。値の根拠は [ae-reference.md](ae-reference.md)。**暫定値**は実機計測で再評価するもの。

## 1. デザイントークン

### 1.1 色（Darkest 系を既定。Dark への切替は将来 Issue）

| token | 値 | AE/Spectrum 対応 | 現行からの変更 |
| --- | --- | --- | --- |
| `background` | `#1f1f1f` | PANEL_BACKGROUND_COLOR (Darkest) | `#18181b` → `#1f1f1f` |
| `foreground` | `#c7c7c7` | BODY_TEXT_COLOR | `#f4f4f5` → `#c7c7c7` |
| `surface` | `#262626` | POPOVER/CARD 系の持ち上げ面 | `#1f1f23` → `#262626` |
| `muted` | `#2b2b2b` | ホバー面（白8% on #1f1f1f ≈ #2c2c2c の近似） | `#27272a` → `#2b2b2b` |
| `muted_foreground` | `#8f8f8f` | SECONDARY `#a3a3a3` と PLACEHOLDER `#7d7d7d` の中間（暫定） | `#a1a1aa` → `#8f8f8f` |
| `border` | `#2b2b2b` | TABS_RULE / 微細区切り | `#2e2e33` → `#2b2b2b` |
| `border_strong` | `#383838` | TEXTFIELD_BORDER / CHECKBOX_BOX_BORDER 系 | `#46464e` → `#383838` |
| `accent` | `#1573e6` | BUTTON_CTA / FOCUS_RING | `#3b82f6` → `#1573e6` |
| `accent_hover` / `accent_active` | `with_accent` で導出 | — | 既存機構を維持 |
| `secondary` | `#2e2e2e` | ghost ボタン地 | `#333337` → `#2e2e2e` |
| `secondary_foreground` | `#c7c7c7` | BUTTON_PRIMARY_TEXT | 維持 |
| `selection` | `#267eeb` @20% | ALIAS_HIGHLIGHT_SELECTED (Darkest) | `accent@0.38` → `#267eeb@0.20` |
| `selected_hover`（新規） | `#267eeb` @30% | ALIAS_HIGHLIGHT_SELECTED_HOVER | 新設（CPUI が合成しない場合は widget 側で実装） |
| `ring` | `#1573e6` | TABS_FOCUS_RING | `accent@0.4` → 実色 2px 相当 |
| `danger` | `#d63840` | STATUSLIGHT_NEGATIVE | `#ef4444` → `#d63840` |
| `warning`（新規） | `#d97c11` | STATUSLIGHT_NOTICE | 新設 |
| `success`（新規） | `#278f6c` | STATUSLIGHT_POSITIVE | 新設 |
| `info`（新規・任意） | `#1573e6` | STATUSLIGHT_INFO | accent と同値。省略可 |

注意：

- `foreground #c7c7c7` は現行 `#f4f4f5` より暗い。本文のコントラストは background `#1f1f1f` 上で約 9:1 で WCAG AA を十分満たす。
- `muted_foreground #8f8f8f` は background 上で約 4.9:1（12px 以上で AA）。placeholder・補助文字に使う。**本文には使わない**。
- accent `#1573e6` on `#1f1f1f` は約 3.6:1。白文字 on accent は約 4.0:1 で大きめ文字は AA、通常文字は微妙 → CTA 文字は `#ffffff`、CTA 地は `#1573e6` を維持しつつ、**通常操作は ghost に寄せて CTA 面積を最小化**するのが AE 的。

### 1.2 タイポグラフィ

| token | 値 | 根拠 |
| --- | --- | --- |
| font family | システムフォールバック維持（SF）。AdobeClean 同梱は別 Issue | 権利・容量未決 |
| `font_size_base` | **13px 維持**（暫定。Spectrum 14px との差は実機計測で再評価） | AE パネルは高密度 |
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

### 1.4 ラベル色（AE 既定 16 色へ置換）

現行 Tailwind 系 → AE 既定（ae-reference.md §ラベル色）。**番号表示と 4.5:1 コントラスト制約（#69）は維持**。色値はチップ地であり文字色ではないため、コントラストは「番号文字 vs チップ地」で再計算する（AE 既定色はくすんでいるため、白文字 11px では 4.5:1 を割る色が出る可能性 → 番号文字色を `foreground` または暗色に自動選択するロジックを仕様化）。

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

## 5. CPUI 能力境界（`cpui 0.1.4` ソース確認済み）

`cpui-0.1.4/src/ui/` の実装を確認した結果、想定より宣言的 API が整っている。

| 項目 | CPUI で可能か | 根拠 |
| --- | --- | --- |
| 状態別スタイル | **可能**。`Container::hover/active/focus_within` が `Look` diff として宣言的に適用され、`active` は `hover` の上に重なる。`children_with_response` で `Response::hovered/clicked` も取得可 | `ui/container.rs:537-608` |
| selected+hover 合成 | **要 widget 側実装**。Theme に `selected_hover` は無いが、選択行を自前で `bg(selection)` + 条件付き `hover(|s| s.bg(...))` で合成可能。既存 `ui.list`/`ui.table` が selection をどう描くかは実装 Issue で確認 | `theme.rs`（selection のみ）、`ui/table.rs:827-834` は `theme.muted.alpha(hover)` を使用 |
| Theme カラー | **可能**。`background/foreground/surface/muted/muted_foreground/border/border_strong/accent*/secondary*/danger*/success*/warning*/ring/shadow/scrim/tooltip*/selection` の全フィールドが公開。`success`/`warning`/`danger_*`/`tooltip`/`scrim` は既定値があるので上書きするだけ | `theme.rs:26-116` |
| `with_accent` 導出 | accent 変更時に hover/active/ring/selection/foreground を自動導出 | `theme.rs:392-413` |
| text_scale | `with_text_scale`/`with_font_size` で UI スケール連動の土台あり | `theme.rs:439-514` |
| radius/height | `radius_sm/md/lg`、`control_height_*`、`row_height`、`spacing`、`motion`、`disabled_opacity` 全て公開 | `theme.rs` |
| tooltip 色 | `theme.tooltip`/`tooltip_foreground` が公開。Spectrum 値（`#737373`/`#ffffff`）に合わせられる | `theme.rs:76-78` |
| scrollbar 色 | **未確認**。`ui/scroll.rs` を実装 Issue で確認。公開されていなければ CPUI upstream への最小 patch か既定容認 | — |
| アイコン | `ui.icon(IconName)` + `IconName::ALL`（Lucide 系）で描画可能 | `ui/icon.rs` |
| フォント | FontStack/FontSet でカスタム登録可能だが、AdobeClean の権利・容量未決のため今回はシステムフォント維持 | `cpui-render/src/font.rs` |
| letter-spacing / tabular-nums | **未確認**。`StyledText`/`TextStyle` のフィールドを実装 Issue で確認。無ければ省略（AE 差分として記録） | — |

**境界の結論**：色・寸法・角丸・状態色・tooltip は **aepic 側の Theme 上書きと container API で実現可能**。CPUI upstream への変更が必要なのは scrollbar 色と selected+hover の list/table 組込み表現のみで、いずれも「aepic 側 widget で個別対応 → CPUI に汎用フックが必要なら upstream issue」という順で進める。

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

- `template/src/theme`（または相当）に `ae_theme()` を追加し、既定を新トークンに。
- `ui.rs`：見出し階層を修正、nav を `tabs_underline` に、ラベルチップを 24px+active ring に。
- `catalog.rs`：gap/padding を 4/8/12 に整理、ボタンを ghost/CTA に分離、select 幅を可変に、slider 幅を `w_full` に。
- `panel_view.rs`：NSView background を theme 由来の単一 SoT に（`Theme::dark()` 直書きをやめ、`aepic_panel::theme::AE_PANEL_BACKGROUND` のような公開定数を参照）。
- 17 色ラベル：色値を AE 既定へ置換 + 番号コントラスト維持。
- 既存テスト（widget_rects 等）の rect キーは維持しつつ、サイズ期待値を更新。

## 7. 未決事項（user/実機判断が必要）

1. **既定テーマを Darkest 系 `#1f1f1f` で確定してよいか** — 画像計測は `#1d1d1d` を示唆するが、AE の既定テーマが Dark か Darkest かは未確認。実機で AE の既定パネル色を 1 回計測すれば確定できる。
2. **本文 13px vs Spectrum 14px** — 暫定 13px。実機で AE パネルの実効サイズを計測して決める。
3. **AdobeClean フォントの同梱** — 権利・容量・和文代替が未決。今回はシステムフォント。
4. **UI スケール対応** — AE は UIScale を持つ。aepic は text_scale 機構を既に持つので、テーマを scale 連動にするかは別 Issue。
5. **Dark/Light テーマ切替** — 今回は Darkest 系のみ。AE の 6 テーマ対応は将来 Issue。
