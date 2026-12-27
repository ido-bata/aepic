# Issue #75 証跡：AE 標準パネル適合のための現状分析・設計・実装計画

Issue: https://github.com/ido-bata/aepic/issues/75
比較基準: `b4e3729`（release-0-3-0 固定候補）
作成日: 2026-12-27

## 成果物

| ファイル | 内容 |
| --- | --- |
| [ae-reference.md](ae-reference.md) | AE 標準 UI の参照値：同梱トークン（Spectrum/DVA）、画面計測、コミュニティ検証値、出典一覧、未確定事項 |
| [comparison.md](comparison.md) | 部品別比較表（AE 参照 / 現行 / 提案 / 判定）、問題分析、優先順位 |
| [design-spec.md](design-spec.md) | デザイントークン、コンポーネント、アイコン、レイアウト、インタラクション仕様、CPUI 能力境界 |
| [host-settings.md](host-settings.md) | **ホスト設定の取得・解決・追従設計（正本）**：証拠レベル L1–L4、全トークンの取得経路・取得可否・失敗時 fallback、解決優先順位、ライフサイクル状態機械、全トークン解決対応表、反証条件 C1–C18、未検証事項 |
| [verification-plan.md](verification-plan.md) | **実機検証計画**：実機でしか確定できない事実 V1–V8（確認方法・期待値・影響・代替動作）と、モック/単体試験で先に確定できる動作仕様の分離、実施手順 |
| [issues.md](issues.md) | 実装 Issue 分解案（依存関係・受入条件・検証方法・推奨統合先の技術的根拠） |
| [assets/panel-360-comparison.svg](assets/panel-360-comparison.svg) | 現行 vs 提案の同条件モック（360pt 幅、部品対応が分かる詳細版）**【モック・dark 基準の illustrative】** |
| [assets/proposed-widths.svg](assets/proposed-widths.svg) | 提案デザインの 230/360/640pt 3 幅モック（同一内容・同一縮尺）**【モック】** |
| [assets/current/](assets/current/) | 現行 UI の実レンダ（画面外描画 BMP→WebP、2x、`b4e3729` の catalog-probe 産物）: `top-230/360/640.webp`, `bottom-360.webp` **【実レンダ】** |

## 要約

- **根本原因**：地色の二重管理（`panel_view.rs`/`theme.rs`）、状態色が accent 単系で選択/ホバーが区別しにくい、見出し階層の逆転、ラベル色が AE 既定と不一致、ボタン塗り過多。
- **主要な設計判断（改訂）**：**ホスト解決優先の動的トークン基盤**（native `"PF AE App Suite"` v4 の色・フォント + script `getAppTheme`/`getUseReducedContrast` + テーマ×コントラスト table + approx fallback）。Darkest 固定は撤回。証拠レベル L1–L4 を区別し、L4（実機取得）が無い値を確定値として扱わない。本文 13px/補助 11px、行高 24px・radius 2/4/4（暫定）、ghost ボタン主体 + CTA 1 個、選択=テーマ別ティント/ホバー=白 8%。
- **公開 API**：`HostSettings`/`ThemeSnapshot`/`HostSettingsState`（型は aepic-core、公開ラッパーは aepic-panel）+ `CpuiHost::new_themed`（`Fn(&A)->Theme` theme source を毎フレーム評価し `ctx.set_theme` で自動反映）+ `PanelBackend::theme_background`（NSView layer 連動）+ 生成テンプレートの `ui::` コンポーネントヘルパー（`ghost_button`/`cta_button`/`tabs_underline`/`label_chip`/`section_heading`/`screen_heading`、`Response::clicked()` パターン）。所有者は生成アプリ（`PanelApp`）で、suite は `Ae` が acquire/release を一体管理。開発者は AE 外観設定を意識しない（design-spec §8.0–8.6、実ソース照合済み）。
- **CPUI 境界（静的調査完了）**：色・寸法・状態フック・tooltip・実行時テーマ差替・ボタン variant は `cpui 0.1.4` で実現可能。**blocked**：透過 Offscreen + カスタムフォント（`Offscreen::with_fonts` が doc(hidden)・不透明固定、`set_transparent` が pub(crate)）。**widget 側実装**：selected+hover（`ui/table.rs` は排他合成）、scrollbar 色（`ui/scroll.rs` が内部導出）。**機構なし**：letter-spacing。
- **未実測**：`PF_AppGetColor` の Spectrum 追従・`LABEL_*` のカスタム対応・`PF_GetFontStyleSheet` の UI スケール反映・`getAppTheme` の正確な min version・AE UI スケールのパネル影響は実機認定後に確認（verification-plan.md V1–V8）。
- **推奨リリース**：v0.4.0 または v0.5.0。v0.3.0 固定候補 `b4e3729` には含めない（issues.md「推奨統合先とその技術的根拠」参照）。
- **再監査対応**：Darkest 固定を撤回し、ホスト設定取得・解決・追従の設計を `host-settings.md` に追加。SDK ヘッダ・ExtendScript・Adobe Engineering 回答を照合済み。さらに証拠レベル区分・ライフサイクル状態機械・全トークン解決対応表・公開 API 案・実機検証計画を追加し、実装着手可能な仕様として確定。

## 検証状況

- 参照値は AE 2027 同梱ファイル（DVAColorThemesV6.xml、dvaui resources）から抽出した公式トークンに基づく。
- 画面計測は Adobe 公式ドキュメント画像 25 枚の画素解析。縮尺不明のため pt 値への換算は行わず、相対構造のみ使用。
- 実機での AE パネル計測・並置比較は未認定のため未実施。
- **視覚資料の構成**：現行側は `b4e3729` の catalog-probe による実レンダ WebP（230/360/640pt、2x）を `assets/current/` に収録。提案側は同一内容・同一縮尺の SVG モック（`proposed-widths.svg`）と 360pt 詳細対比（`panel-360-comparison.svg`）。提案側の実レンダは Issue A–F 実装後に同じ probe 経路で生成し、同条件比較を完成させる（容量制約により今回はモックまで）。
