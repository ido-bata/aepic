# #75 実機検証計画：未検証事項の確定手順

本書は「実機でしか確定できない事実」と「モック/単体試験で先に確定できる動作仕様」を分離し、前者の確認手順・前提条件・期待値・影響範囲を定義する。設計上の未決事項を実機待ちへ先送りせず、実機でしか確定できない事実だけをここに集約する。

## 0. 前提条件

| 条件 | 状態 | 備考 |
| --- | --- | --- |
| 認定済み AE 操作経路 | **未成立**（#68 / ae-a8n #636・#675） | ADR-0010 に基づき、未認定経路では実機操作を行わない。本計画は認定成立後に実行する |
| 検証専用 macOS 環境 | 未確保 | 既存 AE セッションに触れない。検証専用の AE インスタンスが必要 |
| ExtendScript 実行経路 | 認定待ち | `app.getAppTheme()` 等の確認に必要。aepic の `execute_script` 経路または AE のスクリプトパネル |
| 検証対象ビルド | Issue A0 実装後 | `HostSettings` の取得層が実装されていないと native/script 値を観測できない。当面は ExtendScript とネイティブダンプ用の診断パネルで代替可能 |

## 1. 実機でしか確定できない事実（V1–V8）

V1–V8 はすべて未実施。各項目の結果は AE/SDK 版と OS、suite の取得結果、getter ごとの成功／失敗を分けて記録する。

### V1 `PF_AppGetColor` の Spectrum 追従

- **確認方法**: AE テーマを dark→darkest→light と切替えながら、診断パネルで `PF_AppGetColor(PANEL_BACKGROUND)`・`PF_AppGetColor(TEXT)`・`PF_AppGetBgColor` を取得し、値の変化を記録する。CTA 色は getter ではなく参照表と対応部品を比較する。
- **判定**: 変化の有無だけでは正しさを示さない。AE 側で役割に対応する色を照合し、非対応が確認できた組を V8 に記録する。
- **代替動作**: 取得不能・非対応と確認した項目は table → approx（host-settings.md §2.1）。

### V2 `PF_App_Color_LABEL_*` のユーザー値対応

- **確認方法**: 変更前後に名前付き `LABEL_0..16` を全件記録し、編集可能な番号を一つずつ識別できる色に変更して対応を照合する。None は変更できると仮定せず別記する。主要色は別に記録する。
- **判定**: 番号対応、カスタム追従、旧値、取得不能を区別する。検証パネルの getter 成功だけで表示採用しない。
- **表示仕様**: 結果を採用条件に反映する別の仕様更新までは参照色＋番号（host-settings.md §2.1、Issue D）。

### V3 `PF_GetFontStyleSheet` の size と UI スケール

- **確認方法**: AE の Appearance 設定で UI スケールを 100%/150%/200% に変更し、`PF_GetFontStyleSheet(APP)` の `size` フィールドを各段階で取得。
- **判定**: size の単位、style とフォント番号の意味、名前のエンコーディング、倍率と文字幅への関係を分けて記録する。比例しても採用できる単位・寸法とは限らない。
- **表示仕様**: size/style は照合用。確認と採用条件の更新までは暫定寸法とプラットフォームフォントを使い、AE UI スケールを推定しない。

### V4 `app.getAppTheme()` の正確な min version

- **確認方法**: AE 25.0/26.x/27.x の各バージョンで `app.getAppTheme()` を ExtendScript から呼び、存在確認。
- **判定**: ExtendScript の実測した版・可否を記録する。Adobe Engineering 回答は調査の出発点であり、UXP の版情報を導入・削除の根拠にしない。
- **代替動作**: feature detection（`typeof app.getAppTheme === 'function'`）で既に吸収。min version はドキュメント上の正確性の問題で、動作には影響しない。

### V5 AE UI スケールがパネルに効くか

- **確認方法**: UI スケール 100%/150% で aepic パネルを表示し、`PF_GetFontStyleSheet` の size・`CpuiHost.scale`（backing scale）・実際の描画サイズを比較。
- **期待値**: AE UI スケールがパネルのポイントサイズ・フォントに影響するか、backing scale のみか。
- **影響**: AE UI スケール追従を追加検討するための証拠。現行設計では backing scale のみ適用する。
- **代替動作**: backing scale（Retina 2x 等）のみ対応。AE UI スケールは未対応として記録。

### V6 テーマ変更時の native 色更新

- **確認方法**: 表示中にテーマを切り替え、同じ Suite 4 handle の getter 結果、試行時刻、実際に提示したフレームを別々に記録。非表示中の変更も比較する。
- **判定**: 取得試行と返値の鮮度を区別する。既定の試行期限は native 2 秒／script 30 秒＋wake 待ち。観測済みの再表示では両経路を試す。getter が以前の値を返すだけでは suite を再取得しない。
- **代替動作**: 非対応が確認されたトークンは table を使う。script の設定取得は native の差分に依存しない。

### V7 Reduced Contrast の設定と描画値の変化

- **確認方法**: 同じテーマで Reduced Contrast を切り替え、`true` / `false` / 取得不能を区別して記録。主要 RGB、部品色、フォント情報を照合し、設定だけ変わる場合も記録する。
- **判定**: 高コントラストとは同一視せず、設定別の表に入れられる対応だけを特定する。RGB が不変でも取得失敗とはみなさない。
- **代替動作**: 設定別の対応が確認できないか取得不能ならテーマ共通行。false への代入、一律強調、メトリクス不変時の再配置は行わない（C2/C15）。

### V8 native 値と table 値の対応関係

- **確認方法**: V1 と同時に、`PF_AppGetColor` が返す各色を DVAColorThemesV6.xml の対応トークンと照合し、一致・近似・不一致を分類。
- **判定**: 表との差だけでレガシー認定しない。対象部品との対応・鮮度を確認し、非対応と確認したトークンだけを table に降格する（host-settings.md §2.1）。

## 2. モック/単体試験で先に確定できる動作仕様

実機を待たずに実装・検証できる項目。以下は実装後の試験計画であり、静的根拠と明記した行を除き実施結果ではない。

| 項目 | 確定方法 | 対応 Issue |
| --- | --- | --- |
| `HostSettings` の状態機械（`Uninit`/`Resolving`/`Resolved`/`Stale`/`Degraded`）の遷移 | 単体試験で suite/script をモックし、各遷移を検証 | A0 |
| 部分失敗時の降格（native のみ成功・script のみ成功・全失敗） | 同上 | A0 |
| `ThemeSnapshot` → `Theme` 変換（dark/darkest/light table + approx fallback） | 単体試験で全テーマ・全フォールバックを検証 | A |
| NSView 背景と画像の同世代提示 | 出力対を局所試験し、実際の layer 反映は許可された環境で別途確認 | A |
| テーマ変更時の再描画・再レイアウト規則 | モックで `ThemeSnapshot` を差し替え、frame/resize の挙動を検証 | A |
| C1–C20 のうち実機非依存のケース | host-settings.md §3。旧マクロ／生成物の型検査、色のみの画素差、入力と rect の世代、None と一括 Undo の回帰を含む | A0, A, D |
| 見出し階層・タイポグラフィの修正 | 画面外描画で 230/360/640pt を確認 | B |
| 状態色・選択/ホバー/フォーカスの合成 | 画面外描画で selected/hover/selected_hover を確認 | C |
| ラベル色の table/approx フォールバック | 単体試験で 17 色のコントラストを検証（#69 制約） | D |
| ボタン ghost/CTA・幅の可変化 | 画面外描画で 3 幅を確認 | E |
| アイコン・タブ・区切り | 画面外描画で確認 | F |
| ~~CPUI widget の scrollbar 色・selected+hover・letter-spacing~~ → **静的調査で確定済み**（design-spec §5）：scrollbar 色はテーマ非公開の内部導出、selected+hover は排他合成、letter-spacing は機構なし。残るのは upstream issue 化の判断のみ | `ui/scroll.rs:286-310`/`ui/table.rs:826-834`/`ui.rs:195-208` を精査済み | H |
| CPUI フォント適用の blocked 解除 | upstream が透過+FontSet の公開 API を追加した場合に `Offscreen::with_fonts` 相当で `FontSpec::Name` が AE フォントを解決できるかを確認 | H → A0 フォント経路の有効化 |

## 3. 実機検証の実施手順（認定成立後）

1. **環境準備**: 検証専用 macOS 環境に AE 2027（または対象バージョン）をインストール。aepic パネルをビルド・配置。
2. **V1–V8 の順次確認**: 各項目の「確認方法」に従い、診断パネルまたは ExtendScript で値を取得・記録。
3. **結果の記録**: 各項目の「期待値」に対する実測値を本書または Issue G のコメントに記録。
4. **設計への反映**: 確定した事実に基づき、host-settings.md §2.1 の優先順位・design-spec.md §1 の値・issues.md の受入条件を更新。
5. **フォールバックの検証**: V1–V8 で「取れない」ことが判明した項目は、対応する fallback（table/approx）が正しく動作することをモックで再確認。

## 4. 実機検証で「取れない」と判明した場合の影響

| 項目 | 取れない場合の影響 | 影響範囲 |
| --- | --- | --- |
| V1 native が固定値 | 背景・文字色は table 優先に修正 | host-settings.md §2.1、design-spec.md §1.1 |
| V2 LABEL_* がユーザー値を返さない | ラベル色は AE 既定 table に留まる。カスタムラベルは反映されない制限を明記 | design-spec.md §1.4、issues.md Issue D |
| V3 font size が UI スケール非対応 | 固定値 + backing scale のみ。AE UI スケールは未対応 | design-spec.md §1.2、host-settings.md §2.6 |
| V4 対象 AE にメソッドがない | feature detection で該当設定のみ不明 | host-settings.md §1.1、issues.md Issue A0 |
| V5 UI スケールがパネルに効かない | backing scale のみ対応で確定 | design-spec.md §1.3、issues.md Issue A |
| V6 native 色がキャッシュされる | script 長周期でテーマ名を検出し table を切替 | host-settings.md §2.2、issues.md Issue A0 |
| V7 設定取得不能／対応行なし | 設定は取得結果のまま保持し、描画はテーマ共通行 | host-settings.md §2.1、design-spec.md §1.1 |
| V8 対象部品への非対応を確認 | 当該組だけ table に降格 | host-settings.md §2.1、§2.6 |
