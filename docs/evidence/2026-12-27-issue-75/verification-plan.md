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

各項目: 確認方法 → 期待値 → 確定後の設計への影響 → 取れない場合の代替動作。

### V1 `PF_AppGetColor` の Spectrum 追従

- **確認方法**: AE テーマを dark→darkest→light と切替えながら、診断パネルで `PF_AppGetColor(PANEL_BACKGROUND)`・`PF_AppGetColor(TEXT系)`・`PF_AppGetColor(BUTTON_CTA_BACKGROUND_COLOR)` を連続取得し、値の変化を記録。
- **期待値**: テーマ切替で値が変わる（Spectrum 追従）か、変わらない（レガシー固定値）か。
- **影響**: 変わる → native 優先で正しい。変わらない → 背景・文字・ボタン色は table（テーマ名→DVA 値）を優先し、native は「レガシー値」として使わない判定が必要。§2.1 の優先順位を「色は table 優先、native は補助」に修正する可能性がある。
- **代替動作**: native が固定値を返す場合でも table がテーマ名に追従するため、見た目の破綻はない。native 値は「存在するが古い」扱いで無視する。

### V2 `PF_App_Color_LABEL_*` のユーザー値対応

- **確認方法**: AE のラベル設定で Label 1 の色を既定（Red `#B53838`）から別色（例: Blue `#677DE0`）に変更し、`PF_AppGetColor(LABEL_0)`（または対応 index）を取得。17 色全てで同様に確認。
- **期待値**: 変更後の色が返る → ユーザー値をそのまま使える。既定色のまま → ユーザー値は取れず table（AE 既定）に留まる。
- **影響**: 取れる → 「ラベル番号から色を推定しない」要件を完全に満たす。取れない → AE 既定 16 色 table を使い、「ユーザーがカスタムしたラベル色は反映されない」制限を仕様として明記。
- **代替動作**: table の AE 既定 16 色で描画。番号表示は維持（番号が唯一の正直な識別子）。

### V3 `PF_GetFontStyleSheet` の size と UI スケール

- **確認方法**: AE の Appearance 設定で UI スケールを 100%/150%/200% に変更し、`PF_GetFontStyleSheet(APP)` の `size` フィールドを各段階で取得。
- **期待値**: size がスケールに比例して変わる → UI スケールを反映するフォントサイズとして採用できる。変わらない → size はフォント固有サイズであり、UI スケールとは別系統。
- **影響**: 反映する → `font_size_base` を `PF_GetFontStyleSheet` の size から導出できる。反映しない → 固定値（13px）+ backing scale のみ対応し、AE UI スケールは未対応として記録。
- **代替動作**: 固定値 + `with_text_scale` の土台のみ。AE UI スケールへの追従は将来 Issue。

### V4 `app.getAppTheme()` の正確な min version

- **確認方法**: AE 25.0/26.x/27.x の各バージョンで `app.getAppTheme()` を ExtendScript から呼び、存在確認。
- **期待値**: AE 25.0 から存在（Adobe Engineering 回答）か、27.0 から（UXP docs 表記）か。
- **影響**: min version が判明すれば feature detection の対象範囲を確定。25.0 未満では script 経路なし → native 色のみ + 既定テーマ table。
- **代替動作**: feature detection（`typeof app.getAppTheme === 'function'`）で既に吸収。min version はドキュメント上の正確性の問題で、動作には影響しない。

### V5 AE UI スケールがパネルに効くか

- **確認方法**: UI スケール 100%/150% で aepic パネルを表示し、`PF_GetFontStyleSheet` の size・`CpuiHost.scale`（backing scale）・実際の描画サイズを比較。
- **期待値**: AE UI スケールがパネルのポイントサイズ・フォントに影響するか、backing scale のみか。
- **影響**: 影響する → `ui_scale` トークンを導入し `with_text_scale` で連動。影響しない → backing scale のみ対応で確定。
- **代替動作**: backing scale（Retina 2x 等）のみ対応。AE UI スケールは未対応として記録。

### V6 テーマ変更時の native 色更新

- **確認方法**: パネル表示中に AE テーマを切替え、ポーリング間隔（2–5 秒）内に `PF_AppGetColor` の主要色が変わるかを観測。即時変わるか、再取得が必要か。
- **期待値**: `PF_AppGetColor` を呼ぶたびに最新値が返る → ポーリング差分で検出可能。キャッシュされた値が返る → suite の再取得または別契機が必要。
- **影響**: 即時反映 → 現行のポーリング設計で十分。キャッシュ → `ReleaseSuite`→`AcquireSuite` の再取得または script 長周期での補完が必要。
- **代替動作**: script `getAppTheme()` の長周期再取得（30 秒 or 表示再開時）でテーマ名の変化を検出し、table を切替える。

### V7 高コントラスト時の PF 色変化

- **確認方法**: `getUseReducedContrast()` = true/false で `PF_AppGetColor` の主要色・`PF_GetFontStyleSheet` のスタイルを比較。
- **期待値**: 色が変わる → native 値をそのまま使い table のコントラスト別分岐は不要。変わらない → table のコントラスト別値を優先。
- **影響**: 変わる → `getUseReducedContrast()` は「補助情報」として記録するのみ。変わらない → コントラスト別 table が必須。
- **代替動作**: table のコントラスト別値で描画。`getUseReducedContrast()` は script で取得可能なため、native が反映しなくても対応可能。

### V8 native 値と table 値の対応関係

- **確認方法**: V1 と同時に、`PF_AppGetColor` が返す各色を DVAColorThemesV6.xml の対応トークンと照合し、一致・近似・不一致を分類。
- **期待値**: native 値が Spectrum の対応トークンと一致または近似 → native 優先で問題なし。一致しない → native は「レガシー値」として table を優先するトークンを特定。
- **影響**: §2.1 の優先順位（色・フォントは native 優先、Spectrum 固有は table 優先）を、トークンごとに「native 優先 / table 優先 / 併用」に確定する。
- **代替動作**: native 値と table 値が矛盾するトークンは table を優先（Spectrum が AE の実装値であるため）。native は「存在するが古い」扱い。

## 2. モック/単体試験で先に確定できる動作仕様

実機を待たずに実装・検証できる項目。Issue A0–H の受入条件の多くはこちら。

| 項目 | 確定方法 | 対応 Issue |
| --- | --- | --- |
| `HostSettings` の状態機械（`Uninit`/`Resolving`/`Resolved`/`Stale`/`Degraded`）の遷移 | 単体試験で suite/script をモックし、各遷移を検証 | A0 |
| 部分失敗時の降格（native のみ成功・script のみ成功・全失敗） | 同上 | A0 |
| `ThemeSnapshot` → `Theme` 変換（dark/darkest/light table + approx fallback） | 単体試験で全テーマ・全フォールバックを検証 | A |
| `panel_view.rs` の NSView background と `ThemeSnapshot` の連動 | 画面外描画で背景色を検証 | A |
| テーマ変更時の再描画・再レイアウト規則 | モックで `ThemeSnapshot` を差し替え、frame/resize の挙動を検証 | A |
| C1–C18 のうち mock 指定のケース | host-settings.md §3 の表に従い単体試験 | A0, A |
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
| V4 min version が 27.0 | AE 25–26 では script 経路なし。feature detection で吸収 | host-settings.md §1.1、issues.md Issue A0 |
| V5 UI スケールがパネルに効かない | backing scale のみ対応で確定 | design-spec.md §1.3、issues.md Issue A |
| V6 native 色がキャッシュされる | script 長周期でテーマ名を検出し table を切替 | host-settings.md §2.2、issues.md Issue A0 |
| V7 PF 色がコントラスト非対応 | table のコントラスト別値を優先 | host-settings.md §2.1、design-spec.md §1.1 |
| V8 native と table が矛盾 | 矛盾トークンは table 優先に確定 | host-settings.md §2.1、§2.6 |
