# #75 現行 UI の部品別比較・問題分析

比較基準：AE 標準パネル（参照値は [ae-reference.md](ae-reference.md)）。現行：`b4e3729` の生成 UI（`template/src/ui.rs` + `catalog.rs`）と aepic-panel ホスト層（`cpui_host.rs`/`panel_view.rs`）。

**証拠種別の凡例**：【実測】= AE 2027 同梱ファイルから抽出した公式トークンまたは画面計測。【推定】= 複数の独立した公開実装が一致するコミュニティ検証値。【モック】= SVG/画面外描画による illustrative 表現（実機の AE パネルではない）。本書の「AE 参照」列は主に【実測】、寸法の一部は【推定】を含む。

凡例：分類 = **標準相当**（AE 標準パネルに対応物がある）/ **拡張**（AE に無いが妥当な拡張）/ **不整合**（標準と矛盾）/ **不明**（実機確認待ち）。

## 1. パネル外周・背景

| 項目 | AE 参照 | 現行 | 提案 | 判定 |
| --- | --- | --- | --- | --- |
| パネル地色 | ホスト現在値（`PF_App_Color_PANEL_BACKGROUND`）+ テーマ別 table。dark=`#333333`/darkest=`#1f1f1f`、計測 `#1d1d1d` | `#18181b`（Theme::dark().background を NSView にも直書き） | ホスト解決値（host-settings.md §2）。dark 参考 `#333333` | **不整合**：現行は AE より明るく青みがある。同じ値が `panel_view.rs` と `theme.rs` の 2 箇所にあり片方だけ変えると透過時に地色が割れる構造的欠陥あり |
| 外周枠・角丸 | パネルは dock 内で角なし（OS がクリップ）。Spectrum PANEL_BORDER `#080808`、角丸トークンなし | CPUI div は角丸なし、theme radius は別用途 | 角丸なし維持 | 標準相当（現行も問題なし） |
| 透過・初回描画 | AE は不透明パネル | `panel_view.rs` が NSView background を `#18181b` に固定。CPUI Offscreen の transparent ターゲットと二重管理 | NSView 側の色を theme 由来の単一 SoT へ。初回フレーム前の地色も同色に | **不整合（構造）**：値の二重管理は #69 以前からの既知リスク。地色変更と同時に直すべき |

## 2. 見出し・タイポグラフィ

| 項目 | AE 参照 | 現行 | 提案 | 判定 |
| --- | --- | --- | --- | --- |
| 本文サイズ | Spectrum 14px / line-height 1.5 | 13px（TYPE_SCALE body） | **13px 維持**（理由：AE ネイティブパネルは 14px より密。14px 化は横幅 230pt で日本語が早く溢れる。暫定値として実機計測で再評価） | 要検討（暫定） |
| 見出し | パネル見出しは小さく控えめ（Spectrum PANEL_HEADER 14px・通常 weight） | heading `17px` / `text_lg` 17px 相当を画面内に多用（「Layer Labels」`text_base().font_weight(FontWeight::SEMIBOLD)`、各 section `heading()`） | パネル内見出しは `text_sm`（11px）+ `muted_foreground` + letter-spacing で Spectrum SUBHEADING 風に。画面タイトルは 13px semibold | **不整合**：現行は「見出しが大きすぎて本文より目立つ」逆転構造。AE のパネル見出しは枠線＋小文字の控えめ表現 |
| 書体 | AdobeClean（→ Source Sans Pro → システム） | CPUI 既定（macOS は San Francisco 系フォールバック） | システムフォント維持。AdobeClean の同梱・読込は権利・容量・和文代替の未決事項があり別 Issue | 標準相当（近似として許容、差分は記録） |
| 等幅 | Source Code Pro / Monaco | CPUI 既定の monospace フォールバック | 変更なし | 不明（AE 実使用フォントは未確認） |

## 3. ツール列・ナビゲーション

| 項目 | AE 参照 | 現行 | 提案 | 判定 |
| --- | --- | --- | --- | --- |
| ビュー切替 | AE パネルはタブ/セグメントではなくパネル自体のドック切替。パネル内に「Labels/Components」相当の複数ビューを持つ標準部品は無い | `nav.segmented()` で Labels/Components を切替 | **拡張として維持**するが、見た目は Spectrum タブ（compact 32px、下線ルール）寄りに。文字だけのセグメントは AE ではパネルタブに近い | 拡張（妥当） |
| パネルタブ | Spectrum TABS: 高 48px（compact 32px）、項目間隔 24px、ルール 2px `#2b2b2b`、選択はアクセント下線 | CPUI `tabs`/`segmented` は塗り pill 型 | 生成物では「パネル内の機能切替」を pill ではなく**下線タブ**で表現する component を用意（AE パネルタブの視覚言語に近い） | **不整合**：pill 型は Spectrum TABS の下線型と別物 |

## 4. 一覧行・リスト・テーブル

| 項目 | AE 参照 | 現行 | 提案 | 判定 |
| --- | --- | --- | --- | --- |
| リスト行高 | Spectrum SELECTLIST 32px、ネイティブ一覧は実測不能（画像 px 周期≈35/文字高≈9 の相対値のみ） | テーマ row_height 28px、catalog list は 24px、ui.rs レイヤー一覧は `text_sm` 自由行 | **24px 維持**（理由：230pt 幅での日本語長文と密度のバランス。Spectrum 32px はデスクトップフォーム向けでパネル一覧には大きい。実機計測後に再評価する暫定値） | 要検討（暫定） |
| 行選択 | Spectrum 選択面はアクセント `#267eeb` @20% のティント、ホバーは白 7–8% | `selection = accent @0.38`（不透明度が高くベタ塗りに近い） | 選択 `#267eeb` @20%、hover `surface`→白8%相当 `#2b2b2b` | **不整合**：現行の選択が強すぎてホバーと区別がつきにくい |
| 行区切り | Spectrum テーブル枠 1px `#262626`、区切りは極薄 | CPUI list/table は theme.border `#2e2e33` | border `#2b2b2b`、区切り線は `border` を 50% に落とすか行 hover 時のみ表示を検討 | 要検討 |
| テーブル | Spectrum TABLE: セル高 48px・padding 16/14px・文字 14px・見出し 11px・角丸 4px | catalog `table()` 既定（CPUI 値） | 生成 catalog の表は「設定表」用途なので Spectrum 値に寄せる：見出し `text_sm` muted、行高はコンパクトに | 要検討 |
| スクロールバー | dvaui スキン: つまみ dark `#909090` / hover `#b2b2b2`、細いオーバーレイ型 | CPUI 既定スクロールバー | 色は theme で近似可能、太さ・自動非表示は CPUI 依存（後述の境界） | 不明（CPUI 依存） |

## 5. ラベル（AE Label 列との関係）

| 項目 | AE 参照 | 現行 | 提案 | 判定 |
| --- | --- | --- | --- | --- |
| ラベル色 | 既定 16 色は「くすんだ」パステル系（B53838, E4D84C, 677DE0…）、None=#595959 | `LABEL_COLORS` は Tailwind 高彩度系 | **AE 既定 16 色へ置換**。番号表示は維持（AE も番号で管理）。コントラスト 4.5:1 制約（#69）は維持 | **改善（色の正しさ）**：現行パレットは AE のラベル色と一致せず「AE のラベルを再現する」目的に対して誤り |
| ラベル UI | AE はラベルを「列の小さな色チップ」で表示し、色自体はプリファレンス依存 | 30pt 角丸 6px の角チップ＋番号、hover と active で同じ ring | チップを小さく（24–28px）、番号を中央、hover=明るさ変化、active=ring（`border_strong`）で**選択中のラベルを区別**。現行は hover==active で区別不能 | **不整合**：hover と選択が同一表現は「どれを適用中か」が分からない |

## 6. 入力・数値・スライダー

| 項目 | AE 参照 | 現行 | 提案 | 判定 |
| --- | --- | --- | --- | --- |
| テキスト入力 | Spectrum TEXTFIELD: 高 32px・角丸 4px・枠 1px(`border_strong` 相当 `#383838`)・padding-x 12px・背景はパネルより暗い inset（`#080808`/`#262626`）・フォーカス枠 2px アクセント | CPUI text_input 既定（theme 由来） | theme で `surface`/`border` を AE inset 系に寄せ、フォーカスリングを accent に。placeholder は `muted_foreground` | 要検討 |
| 数値入力 | AE の数値フィールドはスピナー付き、単位は別テキスト | `number_input` + 範囲 text | 変更なし（AE 標準に十分近い） | 標準相当 |
| スライダー | Spectrum SLIDER: 全高 32px・トラック高 2px・ハンドル 16px・最小幅 100px | CPUI slider 既定 + `w160` 固定 | 幅は `w_full` か `min_w(100)` に。トラック 2px は CPUI 既定と近いか要確認 | 要検討（CPUI 依存） |
| チェックボックス | Spectrum CHECKBOX: 行高 32px・ボックス 14px・チェック 10px・角丸 2px・枠 2px | CPUI checkbox（box = font_size+2 ≈ 15px、角丸 theme.radius_sm 4→実質大きめ） | radius_sm を 4→**2** に、ボックスサイズは CPUI 依存で調整余地確認 | 要検討 |
| トグル/スイッチ | Spectrum SWITCH: 行高 32px、トラック/ハンドル色は上記トークン | CPUI switch 既定 | 色を theme で `#383838`/`#1a1a1a` 系に | 要検討 |
| セレクト | Spectrum DROPDOWN: 高 32px・幅 240px・メニュー最大高 192px・角丸 4px | `select` に `w140` 等の固定幅 | 幅は内容に合わせ `w_full` または `w(px)` 明示。ポップアップ色は theme.surface | 要検討 |

## 7. ボタン

| 項目 | AE 参照 | 現行 | 提案 | 判定 |
| --- | --- | --- | --- | --- |
| 通常ボタン | Spectrum ACTION_BUTTON は ghost 型（透明地+1px 明枠+14px 文字）。塗りは CTA のみ | `.button()` = secondary 塗り、`.primary()` = accent 塗り | 通常操作は ghost（border + surface）、破壊的/確定的 CTA のみ accent 塗り。**「Apply label」等の主操作を primary 塗りにする現行は CTA 過多** | **不整合**：塗りボタンの多用は AE より強い |
| ボタン高 | 32px 標準 | control_height Medium=32px | 32px 維持 | 標準相当 |
| ボタン角丸 | 4px | radius(6)? CPUI button は theme.radius | radius 4px に統一 | 要検討 |
| 無効状態 | Spectrum DISABLED_OPACITY=0.5、文字/枠を減光 | `disabled_opacity 0.5` + CPUI 既定 | 0.5 維持、色は muted 系 | 標準相当 |
| アイコン併用 | AE はテキストボタンが基本、アイコンのみはツールバー/パネルヘッダ操作 | テキストのみ | テキスト優先。アイコンは「意味が一意で AE に対応物がある操作」に限定 | 標準相当 |

## 8. 状態表現（hover/press/selected/disabled/focus）

| 項目 | AE 参照 | 現行 | 提案 | 判定 |
| --- | --- | --- | --- | --- |
| ホバー | Spectrum `ALIAS_HIGHLIGHT_HOVER` = 白 7–8% オーバーレイ | CPUI theme.hover = accent 系 or surface | ホスト背景上の白 8% 相当（darkest `#2b2b2b`、dark `#3d3d3d` 系）に統一 | **不整合**：現行 hover が accent 寄りで「選択」と混同 |
| 押下 | `ALIAS_HIGHLIGHT_ACTIVE` = 白 10–15% | CPUI active | 白 12% 相当 `#343434` | 要検討 |
| 選択 | `ALIAS_HIGHLIGHT_SELECTED` = アクセント 20% ティント + 必要に応じ border | `selection = accent@0.38` | アクセント 20% ティント | **不整合**（§4 と同じ） |
| フォーカス | キーボードフォーカスは 2px リング（accent）| CPUI `ring = accent@0.4` | ring を accent 実色 2px に近づける | 要検討 |
| 無効 | opacity 0.5 + muted | 同 | 同 | 標準相当 |
| 「選択中 A とホバー中 B」の区別 | AE は選択面（青ティント）とホバー面（白）が別レイヤーで重なる | CPUI は hover が selection を上書きする実装があり得る | **明示的に「選択+ホバー」状態を定義**（`SELECTED_HOVER` = 青 30%）。CPUI が状態合成をサポートするか確認 | 要検討（CPUI 依存） |
| 失敗・警告 | Spectrum STATUSTIGHT semantic: negative `#d63840` / notice `#d97c11` / positive `#278f6c` / info `#1573e6` | theme.danger=`#ef4444`、warning/success なし | danger/warning/success を Spectrum 値に置換・追加 | **不整合**：現行 danger が明るすぎ、warning/success トークン欠落 |

## 9. スクロール・レイアウト密度

| 項目 | AE 参照 | 現行 | 提案 | 判定 |
| --- | --- | --- | --- | --- |
| 外周 padding | Spectrum PANEL padding-x 24px（広い）だがネイティブパネルはもっと密 | `p(10)`/`p(8)`/`gap(8)` | 12–16px 程度に整理（Spectrum 24px はフォームパネル向けで 230pt 幅には広すぎ） | 要検討 |
| 密度 | AE は高密度（1 行 ≒ 文字高の 3.5–4 倍の相対計測） | gap 4–14 が混在、section gap 14 | gap を 4/8/12 の 3 段に整理 | **不整合**：gap の種類が多くリズムがない |
| 長い日本語 | AE はテキストを truncate + tooltip、パネル幅はユーザー可変 | `truncate()` 使用箇所と非使用が混在 | 全テキスト行に truncate または wrap 方針を明文化。ボタン/ラベルは truncate、説明文は wrap | 要検討 |
| 画像 | Spectrum に画像規格なし。AE のサムネイルは固定比 | `img()` Contain/Stretch/Cover | 現行の fit options は拡張として妥当 | 拡張（妥当） |
| グリッド | — | `grid(96)` 固定 | `min_w` + wrap で可変にする方が AE 的（グリッドは AE 標準でないため拡張のまま） | 拡張 |

## 提案の評価判定（改善・不変・退行）

各提案を「現行比で AE 適合が改善するか」で明示する。**退行**は現行より AE から遠ざかるもの。

| 提案 | 判定 | 理由 |
| --- | --- | --- |
| 地色 `#18181b` → ホスト解決値（native `PANEL_BACKGROUND`） | **改善** | ホスト現在値を使うため全テーマで AE パネルと一致。native が取れない場合はテーマ別 table にフォールバック |
| 地色の単一 SoT 化（panel_view 直書き廃止） | **改善** | 二重管理による透過・初回描画の色割れリスクを構造的に除去 |
| 本文 13px 維持・見出し 17→13px/セクション 11px | **改善**（暫定） | 見出し逆転を解消。13px は AE ネイティブ高密度に近い暫定値。14px 化は実機計測待ち |
| 選択 `accent@0.38` → `#267eeb@20%`、hover `#2b2b2b` | **改善** | Spectrum ALIAS_HIGHLIGHT と一致。「選択 A・ホバー B」の区別が可能になる |
| `selected_hover` 合成の widget 実装 | **改善**（条件付き） | CPUI Theme に無いが container `hover`/`active` フックで実現可能。widget 側実装が増える点はコスト |
| danger `#ef4444`→`#d63840`、warning/success 追加 | **改善** | Spectrum semantic 値に一致。warning/success は現行欠落 |
| radius 4/6/10 → 2/4/4 | **改善** | Spectrum の角丸体系（2px checkbox、4px controls）に一致。10px は AE に存在しない |
| row_height 28→24 | **改善**（暫定） | 高密度パネルとして妥当。Spectrum 32px はデスクトップフォーム向け。実機計測で確定 |
| ボタン ghost 主体・CTA 1 個 | **改善** | Spectrum の「primary=ghost、塗り=CTA のみ」に一致。塗り過多を解消 |
| nav を pill → 下線タブ | **改善** | Spectrum TABS の下線型に近い。pill は AE に無い表現 |
| ラベル色 Tailwind → AE 既定 16 色 | **改善** | AE ラベル再現という機能目的に対して正しい色に。コントラスト制約は維持 |
| ラベルチップ 30→24px + active ring | **改善** | hover==active の区別不能を解消。サイズは Spectrum TAG 24px に一致 |
| gap/padding を 4/8/12 に整理 | **改善** | リズムのある密度。Spectrum PANEL padding 24px は 230pt 幅に広すぎるため 12px を採用 |
| select/slider 幅の固定→可変 | **改善** | 230pt 幅での破綻を防ぐ。AE の可変パネルに適合 |
| 書体 SF 維持（AdobeClean 不採用） | **不変**（近似） | 権利・容量・和文代替が未決。AE との差は記録済み。将来 Issue で再検討 |
| スクロールバー・スライダー細部 | **不明** | CPUI 既定依存。実装 Issue で `ui/scroll.rs`/`ui/slider.rs` を確認して判定 |
| UI スケール連動 | **不変** | `with_text_scale` の土台はあるが、AE UIScale との対応は別 Issue |
| テーマ・コントラスト追従 | **改善** | script `getAppTheme`/`getUseReducedContrast` + native 色で動的解決（host-settings.md）。Darkest 固定は撤回 |
| 画像 fit options・グリッド | **不変** | AE 標準に対応物がない拡張として妥当。現行維持 |

**退行リスク**：
- `muted_foreground` はテーマで値が変わる（dark `#bababa`/`#8f8f8f`、darkest `#a3a3a3`/`#8f8f8f`）。11px 補助文字で 4.5:1 を下回らないことを**テーマ別に検証**する必要がある。
- `foreground #c7c7c7` への変更は本文を暗くする。背景が明るい環境やハイコントラスト設定では読みにくくなる可能性 → 将来のテーマ切替 Issue で Light 対応が必要。
- 行高 24px は日本語の descender（「g」「y」等）で窮屈になる可能性 → 実機計測で 24/28 を確定。

## 問題の根本原因（優先順位付き）

| # | 問題 | 根本原因 | 優先度 |
| --- | --- | --- | --- |
| P0 | 地色 `#18181b` が固定値でホストテーマに追従せず、かつ `panel_view.rs`/`theme.rs` に二重管理 | theme 値を NSView へ手動転記する構造。#69 はコントラストのみ修正し地色は未着手 | 高：全ての色判断の前提 |
| P0 | 選択/ホバー/フォーカスの状態色が accent 単系で「選択 A・ホバー B」が区別しにくい | CPUI Theme が `selection`/`ring` を accent 由来でしか持てない設計 + aepic が accent 系で統一した | 高：操作体系の核心 |
| P1 | 見出し階層が逆転（17px 見出し > 13px 本文、Semibold 多用） | 「画面タイトル」的な発想で Web 的な heading を使った。AE パネルは枠線+小見出し | 高：第一印象 |
| P1 | ラベル色が AE 既定と不一致 | Tailwind パレットを流用。AE ラベル色は「くすんだ」独自系 | 高：機能的誤り（ラベル再現が目的） |
| P1 | ボタンが塗り過多（primary accent 塗りを通常操作に使用） | CTA 概念の欠如 | 中：AE との違和感 |
| P2 | gap/padding/角丸の値が場当たり（4,6,8,10,14, radius 4/6/10 混在） | デザイントークンの spacing/radius 階層が実質未整備 | 中：全体のリズム |
| P2 | warning/success トークン欠落、danger が不一致 | Theme に semantic 3 色のうち danger のみ | 中 |
| P2 | hover==active のラベルチップ | 状態設計の未分化 | 中 |
| P3 | スクロールバー・スライダー細部・行高は CPUI 依存 | フレームワーク境界は design-spec §5 で確定済み：scrollbar 色はテーマ非公開の内部導出（`ui/scroll.rs`）、selected+hover は排他合成（`ui/table.rs`）、letter-spacing は機構なし。フォントは透過 Offscreen+FontSet の公開 API が無く blocked | 低（境界確定済み） |
| P3 | 書体が SF で AdobeClean でない | `PF_GetFontStyleSheet` で名前取得は可能だが、CPUI 0.1.4 では透過 Offscreen に FontSet を渡せず適用 blocked（design-spec §5）。upstream API 追加待ち | 低（blocked として確定） |
