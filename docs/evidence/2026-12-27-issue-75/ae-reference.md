# #75 参照資料：AE 標準 UI の実測・同梱トークン・出典

Issue #75（AE 標準パネルに合わせた既定 UI 全体の再設計）の比較基準を確定するために収集した参照データの正本。値は次の 3 系統に分類する。

- **同梱トークン（確定値）**：AE 2027 同梱ファイルから抽出した公式値。実装が直接参照する値ではないが、Adobe が UI 実装に使うデザインシステムの定義そのもの。
- **画面計測（縮尺未確定）**：Adobe 公式ドキュメント画像の画素計測。画像内の相対構造は使えるが、pt 値への換算は行わない（Issue の条件どおり）。
- **コミュニティ検証値**：複数の独立した公開実装が一致する値。出典を明記し、実機未確認として扱う。

## 対象環境と比較基準

| 項目 | 値 | 根拠 |
| --- | --- | --- |
| 対象 AE | After Effects 2027（ローカルインストール、`/Applications/Adobe After Effects 2027/`）。比較補助に 2026 も存在 | ローカル確認 |
| OS | macOS（Apple Silicon） | ローカル確認 |
| UI テーマ | Light / Dark / Darkest / Middark / Midlight / Lightest の 6 段階 + General を AfterFXLib が定義。**script `getAppTheme()` が返すのは `light`/`dark`/`darkest` の 3 値**（UXP docs・AE Engineering 回答）。DVA の 6 テーマは内部バリアントの可能性があり、script 値と table の対応付けは要検証 | DVAColorThemesV6.xml + UXP docs |
| UI スケール | Appearance 設定に `htUIScale` / `UIScale` が存在し、スケール別生成が前提の構造。抽出トークンは基準スケール（medium 相当）と推定 | AfterFXLib 文字列・dna-vars 構造 |
| 表示倍率 | 未計測（実機未認定のため観測しない） | — |
| 出典の権利 | 同梱ファイルはローカル解析のみ。画像・アイコン素材はリポジトリへ複製しない | — |

### テーマ画像の観測結果（画面計測）

helpx.adobe.com の公式スクリーンショット 25 枚を取得し、画素の色分布を計測した（`.tmp/ae75/img/`、解析スクリプトはワンショット実行でリポジトリ非収録）。

- 全画像でパネル系の支配色は **`#1d1d1d`**（JPEG 誤差 ±8 以内）。`#232323`・`#1e1e1e`・`#1c1c1c` が領域により混在。
- `#333333`（Dark テーマの PANEL_BACKGROUND_COLOR）は支配色としては出ない。**`#1d1d1d` は Darkest テーマの `#1f1f1f` に最も近い**。ただしネイティブ chrome の色が Spectrum PANEL トークンと一致する保証はないため、「Darkest 系の暗さ」として扱い、Dark(`#333`)を候補から外す判断は実機並置で最終確認する。
- 黒 `#000000` はコンポジションビューア等のコンテンツ領域であり、UI chrome ではない。
- 画像にはコールアウト注釈が重なり、行高・コントロール寸法の信頼できる計測はできなかった。**寸法は同梱トークン値を使い、画像から pt を断定しない**。
- 参考の相対計測（`workspaces-panels-viewers-07-ae.jpg`、AE ウィンドウ領域 x≈600–1800）：下部パネル領域で明るい文字帯が約 35 画像 px 周期で検出され、文字帯の高さは約 8–10 画像 px（周期/文字高 ≈ 3.5–4.4）。縮尺不明のため pt には換算しないが、「文字に対して行ピッチが相対的に大きい」構造の傍証として記録する。

## 出典一覧

| ID | 出典 | 内容 |
| --- | --- | --- |
| S1 | `AfterFXLib.framework/Resources/xml/DVAColorThemesV6.xml`（AE 2027、ヘッダ version 1.0.1、生成物） | Drover/Spectrum テーマ: 6 テーマ × 3,350 キーフレーム + 5,822 グローバル値。色は HSV（h:0–360, s/v/a:0–1）。本資料の hex は HSV→RGB 変換・丸め値 |
| S2 | `dvaui.framework/Resources/json/drover-dna-vars.json`（version 7.0.0-alpha.1） | dvaui ネイティブスキンの寸法 DNA：タブ well 28px、ワークスペースタブ 25px、ポップアップ角丸 2px 等 |
| S3 | `AfterFXLib.framework/Resources/json/ae-spectrum-colorthemes.json` | AE 固有色（タイムライン・ラベル・ノブ・ガイド・CTI 等）light/dark/darkest 各 120 キー、rgb 直値 |
| S4 | `dvaui.framework/Resources/` | フォント（AdobeClean / AdobeCleanUX / SourceCodePro / EmojiOneColor の otf+ttf）、アイコン SVG 242 + PNG 956、`spectrum_dark.css` 等 |
| S5 | helpx.adobe.com After Effects ユーザーガイド画像 25 枚 | 画面計測（上記） |
| S6 | コミュニティ検証: motiondeveloper/get-ae-labels, GoodBoyNinja/Get-Layers-Label-Colors-using-CEP（AE プリファレンス `Label Preference Color Section` の独立デコードが一致） | 既定ラベル 16 色 + None |
| S7 | 現行実装 `b4e3729`（`crates/aepic-panel/src/{cpui_host,panel_view}.rs`、`crates/aepic-cli/template/src/{ui,catalog,logic}.rs`） | 現行値 |
| S8 | CPUI `cpui 0.1.4` / `cpui-render 0.1.4` / `cpui-icons 0.1.4`（crates.io） | フレームワーク能力と既定トークン |

## 色トークン（Darkest / Dark）

S1 の KeyFrame（HSV）を hex に変換したもの。`a=` はアルファ。**太字は aepic 既定テーマへ写す主要候補**。

| トークン | Darkest | Dark | 対応する役割 |
| --- | --- | --- | --- |
| `PANEL_BACKGROUND_COLOR` | **#1f1f1f** | #333333 | パネル地色 |
| `ALIAS_BACKGROUND_COLOR_DEFAULT` | #1f1f1f | #333333 | 汎用背景 |
| `DIALOG_BACKGROUND_COLOR` | #1f1f1f | #333333 | ダイアログ地色 |
| `TABLE_BACKGROUND_COLOR` | #080808 | #262626 | テーブル/一覧地色 |
| `LIST_BACKGROUND_COLOR` | #1a1a1a | #2e2e2e | リスト地色 |
| `TEXTFIELD_BACKGROUND_COLOR` | #080808 | #262626 | 入力地色 |
| `CARD_BACKGROUND_COLOR` | #3d3d3d | #262626 | カード地色 |
| `DROPDOWN_BACKGROUND_COLOR` | #2e2e2e | #2e2e2e | ポップアップ地色 |
| `POPOVER_BACKGROUND_COLOR` | #262626 | #262626 | ポップオーバー地色 |
| `BODY_TEXT_COLOR` | **#c7c7c7** | #e3e3e3 | 本文 |
| `DETAIL_TEXT_COLOR` | #c7c7c7 | #e3e3e3 | 補助本文（Spectrum では本文と同色） |
| `SUBHEADING_TEXT_COLOR` | #f0f0f0 | #ffffff | 小見出し |
| `HEADING_*_TEXT_COLOR` | #f0f0f0 | #ffffff | 見出し |
| `PANEL_HEADER_TEXT_COLOR` | #c7c7c7 | #e3e3e3 | パネル見出し |
| `BUTTON_PRIMARY_TEXT_COLOR` | #c7c7c7 | #e3e3e3 | プライマリ（ghost）ボタン文字 |
| `BUTTON_SECONDARY_TEXT_COLOR` | #a3a3a3 | #bababa | セカンダリ文字 |
| `BUTTON_PRIMARY_BORDER_COLOR` | #c7c7c7 | #e3e3e3 | ghost ボタン枠 |
| `BUTTON_CTA_BACKGROUND_COLOR` | **#1573e6** | #1573e6 | CTA（塗り）ボタン |
| `BUTTON_CTA_TEXT_COLOR` | #ffffff | #ffffff | CTA 文字 |
| `LINK_TEXT_COLOR` | **#378df0** | #4c9ef5 | リンク |
| `CHECKBOX_BOX_BORDER_COLOR` | #7d7d7d | #8f8f8f | チェック枠 |
| `CHECKBOX_CHECKMARK_COLOR` | #1a1a1a | #2e2e2e | チェックマーク（塗り上） |
| `CHECKBOX_TEXT_COLOR` | #c7c7c7 | #e3e3e3 | チェック文字 |
| `SLIDER_TRACK_COLOR` | #383838 | #4a4a4a | スライダートラック |
| `SWITCH_TRACK_COLOR` | #383838 | #4a4a4a | スイッチトラック |
| `SWITCH_HANDLE_BACKGROUND_COLOR` | #1a1a1a | #2e2e2e | スイッチハンドル |
| `SWITCH_HANDLE_BORDER_COLOR` | #7d7d7d | #8f8f8f | スイッチハンドル枠 |
| `TEXTFIELD_BORDER_COLOR` | #383838 | #4a4a4a | 入力枠 |
| `TEXTFIELD_TEXT_COLOR` | #c7c7c7 | #e3e3e3 | 入力文字 |
| `TEXTFIELD_PLACEHOLDER_TEXT_COLOR` | #7d7d7d | #8f8f8f | プレースホルダ |
| `TABS_RULE_COLOR` | #2b2b2b | #3d3d3d | タブ下線 |
| `TABLE_HEADER_TEXT_COLOR` | #a3a3a3 | #bababa | テーブル見出し文字 |
| `TABLE_CELL_TEXT_COLOR` | #c7c7c7 | #e3e3e3 | テーブルセル文字 |
| `TOOLTIP_BACKGROUND_COLOR` | #737373 | #737373 | ツールチップ地 |
| `TOOLTIP_TEXT_COLOR` | #ffffff | #ffffff | ツールチップ文字 |
| `STATUSLIGHT_NEGATIVE_DOT_COLOR` | #d63840 | #e34950 | エラー/警告ドット |
| `STATUSLIGHT_POSITIVE_DOT_COLOR` | #278f6c | #2e9e79 | 成功ドット |
| `STATUSLIGHT_NOTICE_DOT_COLOR` | #d97c11 | #e68619 | 注意ドット |
| `STATUSLIGHT_INFO_DOT_COLOR` | #1573e6 | #267eeb | 情報ドット |
| `STATUSLIGHT_NEUTRAL_DOT_COLOR` | #5c5c5c | #6e6e6e | 無彩ドット |
| `TABS_FOCUS_RING_COLOR` ほか | #1573e6 | #267eeb | フォーカスリング |
| `RATING_FOCUS_RING_COLOR` | #1573e6 | #267eeb | フォーカスリング（同系） |
| `ALIAS_HIGHLIGHT_HOVER` | #f0f0f0 a=0.08 | #ffffff a=0.07 | ホバー面（白 7–8%） |
| `ALIAS_HIGHLIGHT_ACTIVE` | #f0f0f0 a=0.15 | #ffffff a=0.10 | 押下面（白 10–15%） |
| `ALIAS_HIGHLIGHT_SELECTED` | #267eeb a=0.20 | #378df0 a=0.15 | 選択面（青ティント 15–20%） |
| `ALIAS_HIGHLIGHT_SELECTED_HOVER` | #267eeb a=0.30 | #378df0 a=0.25 | 選択+ホバー |

補足：

- Spectrum の「primary」ボタンは塗りではなく**透明地+明枠の ghost 形式**。塗りは CTA（#1573e6）のみ。aepic の `.primary()` が accent 塗りなのは Spectrum の CTA に相当し、通常ボタンは border 付き ghost が標準。
- 選択表現は「青ベタ」ではなく**アクセント色の低アルファティント**（Darkest: #267eeb @20%）。行選択とフォーカスを分ける構造。
- `DETAIL_TEXT_COLOR` は BODY と同色。 Spectrum の階層はサイズ（14/11/小見出し）とウェイト（400/700）で作る。

## タイポグラフィ

| 項目 | 値 | 出典 |
| --- | --- | --- |
| 書体 | `adobe-clean`（第一候補）、フォールバック Source Sans Pro → システムフォント | S1 `GLOBAL_FONT_FAMILY_BASE`、S4 同梱 OTF |
| 等幅 | `Source Code Pro` → Monaco | S1 `GLOBAL_FONT_FAMILY_CODE` |
| 和文 | AdobeCleanHanSC / AdobeCleanUX-*-SemiCn 系 | S4、AE `Resources/AdobeCleanUX/` |
| サイズスケール | 10, 11, 12, 14, 15, 16, 18, 20, 22, 25, 28, 32, 36, 40, 45px | S1 `GLOBAL_DIMENSION_FONT_SIZE_*` |
| 既定本文 | **14px / weight 400 / line-height 1.5**（`ALIAS_FONT_SIZE_DEFAULT`=14px） | S1 |
| 補助（DETAIL） | 11px / 400 / 1.5 | S1 `DETAIL_*` |
| 小見出し（SUBHEADING） | 11px / **700** / 1.3 | S1 `SUBHEADING_*` |
| トースト | 14px / 700 / 1.5 | S1 `TOAST_*` |
| ツールチップ | 12px / 400 / line-height 16px | S1 `TOOLTIP_*` |
| テーブル見出し | 11px | S1 `TABLE_HEADER_TEXT_SIZE` |
| フォント同梱 | AdobeClean（4 ウェイト）・AdobeCleanUX（Regular/Bold/It/Light + SemiCn）・SourceCodePro・EmojiOneColor | S4 |

注意：上記は Spectrum/Drover のタイポスケール。ネイティブ dvaui パネルの実効サイズはスケールとスキン依存で、画像計測では確定できなかった。**実機での計測が必要な未確定項目**。

## 寸法トークン（Spectrum コンポーネント、基準スケール）

S1 `ThemeValue`（px）。単位は論理 px。

| 部品 | 寸法 | 出典トークン |
| --- | --- | --- |
| 標準コントロール高（ボタン/入力/チェック行/ラジオ行/スイッチ行/スライダー/ドロップダウン/検索/ツール/ステータスライト/サイクル/フィールドボタン） | **32px** | `*_HEIGHT` |
| ボタン最小幅 | 32px | `*_MIN_WIDTH` |
| アイコン標準サイズ | **18px**（パディング X/Y 各 7px） | `*_ICON_SIZE` |
| テキストフィールド | 高 32px、角丸 4px、枠 1px（フォーカス 2px）、padding-x 12px、文字 14px | `TEXTFIELD_*` |
| ドロップダウン/セレクト | 高 32px、角丸 4px、幅 240px、メニュー最大高 192px | `DROPDOWN_*` |
| チェックボックス | 行高 32px、ボックス **14px**、チェック 10px、角丸 2px、枠 2px | `CHECKBOX_*` |
| ラジオ/スイッチ | 行高 32px | `RADIO_*`/`SWITCH_*` |
| スライダー | 全高 32px、トラック高 **2px**（角丸 1px）、ハンドル 16px、最小幅 100px | `SLIDER_*` |
| タブ（標準） | 高 48px、項目高 48px、項目間隔 24px、ルール高 2px | `TABS_*` |
| タブ（compact） | 高/項目高 32px | `TABS_COMPACT_*` |
| テーブル | セル最小高 **48px**、セル padding 16px/14px、文字 14px、見出し文字 11px・padding-y 10px、枠 1px、角丸 4px | `TABLE_*` |
| セレクトリスト項目 | 高 32px、padding 12px、文字 14px | `SELECTLIST_OPTION_*` |
| パネル | padding-x **24px**、ヘッダ高 48px・文字 14px、下 padding 24px、枠 1px | `PANEL_*` |
| ダイアログ | 最小幅 288px、幅 90% | `DIALOG_*` |
| ツールチップ | 最小高 24px、padding 10px/4-5px、角丸 4px、文字 12px | `TOOLTIP_*` |
| トースト | 最小高 48px、padding 16px/8px、角丸 4px | `TOAST_*` |
| タグ | 高 24px、padding-x 10px、文字 12px、角丸 4px | `TAG_*` |
| カード | 最小幅 240px | `CARD_*` |
| ボタン系角丸 | **4px**（アクション/テキスト/ドロップダウン/テーブル/ツールチップ/トースト共通） | `*_BORDER_RADIUS` |
| キーボードフォーカス | 枠 **2px**（通常 1px から増分）、リング色はアクセント | `*_BORDER_SIZE_KEY_FOCUS` |

## dvaui ネイティブスキン寸法（S2）

| 部品 | 値 |
| --- | --- |
| タブウェル高 | 28px（`tabwellskin-tabwell-height`） |
| タブウェル（タブなし）高 | 11px |
| タブ well 内側余白 | left 11px / right 10px、ストローク 1px |
| ワークスペースタブ高 | 25px |
| ワークスペース切替バー余白 | 12px、ドラッグハンドル幅 21px |
| レイアウトマネージャ掴み | 2px、枠 1px |
| セクション見出し | S: 14px / M: 16px、区切り 3px、右 padding 11–12px |
| ポップアップ | 枠 1px、角丸 2px、矢印 10px、水平線 4px |
| スクロールバーつまみ（dark） | 既定 #909090 / hover #b2b2b2 / 押下 #909090 |
| テーブルセル地（dark） | #2f2f2f |
| テーブル選択行（dark、非強調） | 白 10% |
| テーブルセル地（darkest） | #1a1a1a |
| テーブル選択行（darkest） | 白 10% |

## アイコン

### AE（dvaui 同梱、S4）

- SVG 242 点 + PNG フォールバック 956 点。命名規則: `S_<Name>_<Size>_<Variant>`（`SP_` は Spectrum 系）。サイズ: `Xs` `Sm` `Md` `Lg` `Wi`。状態: `N`(normal) `S`(selected?) `D`(dark?) がファイル名に併記。`CursorID-*` はカーソル別。
- 例: `S_ChevronDown_18_N`、`S_CheckmarkCircle_18_N`、`S_Close_10_N`、`S_Delete_Md_N_D`、`S_Gripper_3x10_N`、`S_HorizToolbarGripper_3x20_N`、`S_DroverThemeSwitcher_{DarkUI,DarkestUI,LightUI}_N`。
- 権利上、Adobe アセットの複製・再配布は行わない。aepic は**意味設計だけを参照**し、自作図形または権利確認済み素材を使う。

### aepic 側（cpui-icons 0.1.4、S8）

- Lucide 系の大規模セット（`IconName` enum、カテゴリ: Actions/Status/Files/Media/Text/Layout/Arrows/Devices/Development/Account/Places/Commerce/Time/Nature/Design/Symbols/Communication）。`IconName::ALL` で全列挙、`name()`/`keywords()`/`category()` あり。`cpui::icon()` 経路で描画可能。
- これで「作成=Plus、解除=Minus/X、リセット=RotateCcw、ロック=Lock、展開=ChevronDown」等の一般操作は権利問題なく賄える。

## AE 既定ラベル色（S6、コミュニティ検証）

AE のラベル色はユーザー設定で変更できる。Suite 4 の `LABEL_*` が macOS の AEGP パネルでその変更に追従するか、番号とどう対応するかは未確認（V2）。本設計では番号を識別子とし、以下を表示用の参照色とする。出典はプリファレンス `Label Preference Color Section` を独立にデコードした 2 実装。

| # | 名前 | 既定色 | # | 名前 | 既定色 |
| --- | --- | --- | --- | --- | --- |
| 1 | Red | #B53838 | 9 | Green | #4AA44C |
| 2 | Yellow | #E4D84C | 10 | Purple | #8E2C9A |
| 3 | Aqua | #A9CBC7 | 11 | Orange | #E8920D |
| 4 | Pink | #E5BCC9 | 12 | Brown | #7F452A |
| 5 | Lavender | #A9A9CA | 13 | Fuchsia | #F46DD6 |
| 6 | Peach | #E7C19E | 14 | Cyan | #3DA2A5 |
| 7 | Sea Foam | #B3C7B3 | 15 | Sandstone | #A89677 |
| 8 | Blue | #677DE0 | 16 | Dark Green | #1E401E |

None は無色（S3: dark `#595959`）。現行 `LABEL_COLORS` は Tailwind 系の高彩度パレットで AE 既定と大きく異なる。AE 既定は「くすんだ」色で、チップ地としては番号判読性を優先する設計が必要（#69 で対応済みの 4.5:1 制約を維持）。

## AE 固有色（S3、抜粋）

`ae-spectrum-colorthemes.json`（dark）より：

- `ae-color-label-color-none` = `rgb(89,89,89)`
- `ae-color-timelinegeaxis-label-text` = `rgba(255,255,255,0.8)`
- `ae-color-timelinegebackground` = `rgb(242,242,242)`（light 側の値。dark 側も同キーで別値。要対応表確認）
- `ae-color-tl-content-divider`、`ae-color-effects-controls-name-row-seperator` 等、パネル内部の区切り色が個別定義されている。

→ タイムライン/エフェクトコントロール等の**コンテンツ領域の色は Spectrum 汎用トークンではなく AE 固有トークン**で管理されている。aepic パネルは「パネル chrome + 汎用コントロール」なので S1/S2 が主参照、S3 はラベル・区切りの参考。

## 未実測・未確定事項

1. **ネイティブパネルの実効フォントサイズ・行高**：Spectrum は 14px/32px 系だが、タイムライン行やプロジェクト行などネイティブ密度の値は画像縮尺不明で確定不能。実機計測または dvaui スキン定数のさらに深い解析が必要。
2. **既定 UI テーマ**：6 テーマの定義は確認できたが、インストール既定値は未確認。画像計測は Darkest 系を示唆。
3. **UI スケールの既定と段階**：`UIScale` の存在は確認。抽出トークンが medium 基準かの確証はなく、small/large での値は未取得。
4. **ネイティブコントロールのホバー/押下/選択の実色**：Spectrum の ALIAS_HIGHLIGHT 系はあるが、dvaui スキン独自の色（例: タイムライン行選択の青みがかった灰）はバイナリ内で未抽出。
5. **アイコンの実サイズ・線幅**：SVG は取得可能だが、パネル内での表示サイズはスキン依存。実機での計測が必要。
6. **タイムライン行高・ラベルチップ形状**：AE のレイヤーラベルは Project/Timeline の Label 列に出る小さな色チップ。形状（角丸矩形か）とサイズは画像では判読限界。実機確認事項。
7. **AE 側ショートカット・ドラッグ操作の完全な一覧**：パネル内で奪ってはいけない操作の網羅は実機観察が必要。
