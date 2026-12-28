# v0.5.0 Starter 受入記録

[親 Issue #75](https://github.com/ido-bata/aepic/issues/75)・
[#83](https://github.com/ido-bata/aepic/issues/83)。
対象は無修正で生成した Labels / Components と、生成ガイドの共通部品を追加した別プロジェクト。
候補 SHA と環境ごとに判定する。以下は統合前の局所結果であり、製品受入ではない。

## 先行検証

| 対象 | 結果 | 証拠の範囲 |
| --- | --- | --- |
| ホスト設定 | [#84](https://github.com/ido-bata/aepic/pull/84) の `23fe4e9` で SDK 非依存の fast / integration 合格。ローカル SDK 型でも取得の模擬試験を実施 | SDK 型と模擬入力を検証。AE 上での返値は未確認 |
| 初回テーマと提示失敗 | [#85](https://github.com/ido-bata/aepic/pull/85) の macOS 画面外試験6件合格 | CPUI の描画順と画像再取得。AppKit 上の提示順は未確認 |
| チップ・タブ | [#86](https://github.com/ido-bata/aepic/pull/86)・[#87](https://github.com/ido-bata/aepic/pull/87) の局所試験。全17色の文字コントラスト、チップ状態の画素差、230/360/640pt のタブ位置とクリックを確認 | 画面外コンポーネント試験。全画面の比較画像ではない |
| Components 操作・画像 | [#87](https://github.com/ido-bata/aepic/pull/87) の macOS 画面外試験。230pt でカウンターの加算・リセットとスクロール後のクリック、色帯で横長・縦長画像の `Contain` / `Stretch` / `Cover` を検証 | `Cover` が端から切り抜いていたため、中央から切り抜くよう修正。画素で余白、切り抜き、枠外へのはみ出しがないことを確認。AE 内の表示・操作は未確認 |
| 無修正生成・ガイド拡張 | `bffe10b` の CLI ソースから生成。配布用 manifest を編集せず、両方の `build.rs` のコード生成と Rust 単体試験各6件を確認 | 既存ローカル依存を使った直接コンパイル。隔離レジストリでの依存解決・標準 CLI による bundle 組立は未実施 |
| v0.5.0 の配布依存 | `cargo package --workspace --no-verify --locked --offline` で5 crate を梱包。梱包済みソースからコンパイルした CLI の `new` を実行し、無修正の生成物に対する `cargo metadata --offline --filter-platform aarch64-apple-darwin` が隔離レジストリから4つの aepic 依存すべてを `0.5.0` で解決。`Cargo.lock` の checksum は各 `.crate` と一致 | パッケージ化と依存解決。隔離 `cargo install`、隔離環境での Rust コンパイル、bundle 組立は未実施 |
| SDK の配布境界 | SDK を外した環境で `aepic-sys` のビルドスクリプトに `sdk-required` を指定し、診断を出してバインディング生成前に停止することを確認 | 局所検証。Starter distribution CI は隔離 CLI と生成物を検査し、SDK なしの bundle ビルドを拒否することを確認する。SDK ありの bundle 検証とは別 |
| SDK ありの bundle | [`6b59823` の局所検証](https://github.com/ido-bata/aepic/pull/88#issuecomment-8117735245) で無修正・拡張版ともコード生成と単体試験各8件に合格。真正 SDK バインディングで arm64 bundle にリンクし、署名、PiPL、エントリーポイント、E2E 境界文字列の不在、一時ディレクトリにコピーした実行ファイルのバイト一致を確認 | キャッシュ済み依存で `rustc` と `aepic package` を実行。隔離レジストリでの標準 `aepic build` と実機ロードは未実施 |
| 旧 `plugin!` | `examples/layerbatch` のテーマ指定なしの展開を macOS のローカル SDK 型で型検査 | マクロ互換の証拠。旧プラグインを起動していない |

## 画面外比較

旧 `b4e3729` と [#87 の Starter](https://github.com/ido-bata/aepic/pull/87) の描画コードを、同じ CPUI 0.1.4・macOS・高さ560pt・backing scale 2×で実行した。AE は起動せず、レイヤー名・ラベル・ロック状態は固定入力。旧版は固定パネル背景、新版はホスト未取得時の代替背景に、透明な描画画素を合成した。最初の表は上端を含む初期表示。

| ビュー | 230pt（旧 → 新） | 360pt（旧 → 新） | 640pt（旧 → 新） |
| --- | --- | --- | --- |
| Labels・混在 | [旧](starter-v050/before-mixed-230.webp) → [新](starter-v050/after-mixed-230.webp) | [旧](starter-v050/before-mixed-360.webp) → [新](starter-v050/after-mixed-360.webp) | [旧](starter-v050/before-mixed-640.webp) → [新](starter-v050/after-mixed-640.webp) |
| Labels・全ロック | [旧](starter-v050/before-locked-230.webp) → [新](starter-v050/after-locked-230.webp) | [旧](starter-v050/before-locked-360.webp) → [新](starter-v050/after-locked-360.webp) | [旧](starter-v050/before-locked-640.webp) → [新](starter-v050/after-locked-640.webp) |
| Components | [旧](starter-v050/before-components-230.webp) → [新](starter-v050/after-components-230.webp) | [旧](starter-v050/before-components-360.webp) → [新](starter-v050/after-components-360.webp) | [旧](starter-v050/before-components-640.webp) → [新](starter-v050/after-components-640.webp) |

- **改善:** 重複タイトルを除き、下線ナビゲーションと24ptチップで Labels の縦方向の占有を減らした。230pt では長いレイヤー名を省略しても、ラベル番号とロック表示が残る。全ロックになると操作不可の理由と無効なチップを表示する。
- **不変:** 旧版・新版とも17スロットと混在状態を表示する。色は AE のカスタム設定を表さない。
- **退行と再検証:** Components の可変幅スライダーが親の幅指定なしでは潰れた。親の列と行を幅いっぱいにして修正し、3幅でトラックが伸び、中央クリックで値が変わることを回帰試験で確認した。
- **AE 標準との差:** [標準 UI の参照](https://github.com/ido-bata/aepic/blob/04b4be4c9668d988cabad99fa8fe9cd151d72772/docs/evidence/2026-12-27-issue-75/ae-reference.md)の選択行、下線、塗りの少ない操作階層に寄せた。透明な ghost 操作では輪郭を常時描かないため、標準資料の枠付き操作とは区別する。AE のラベル列は小さな色チップだが、Starter は編集先を特定するため番号を表示する。参照の縮尺が揃っていないため、実効寸法・配色の一致は判定しない。

### Components のスクロール末尾

同じ条件で Components に下向きスクロールを送り、同じ同梱画像を各モードで表示した。新版は `6b59823` の無修正 Starter を使用し、試験側から fit を切り替えた。セレクトの実操作を証明する画像ではない。

| モード | 230pt（旧 → 新） | 360pt（旧 → 新） | 640pt（旧 → 新） |
| --- | --- | --- | --- |
| Contain | [旧](starter-v050/before-contain-230.webp) → [新](starter-v050/after-contain-230.webp) | [旧](starter-v050/before-contain-360.webp) → [新](starter-v050/after-contain-360.webp) | [旧](starter-v050/before-contain-640.webp) → [新](starter-v050/after-contain-640.webp) |
| Stretch | [旧](starter-v050/before-stretch-230.webp) → [新](starter-v050/after-stretch-230.webp) | [旧](starter-v050/before-stretch-360.webp) → [新](starter-v050/after-stretch-360.webp) | [旧](starter-v050/before-stretch-640.webp) → [新](starter-v050/after-stretch-640.webp) |
| Cover | [旧](starter-v050/before-cover-230.webp) → [新](starter-v050/after-cover-230.webp) | [旧](starter-v050/before-cover-360.webp) → [新](starter-v050/after-cover-360.webp) | [旧](starter-v050/before-cover-640.webp) → [新](starter-v050/after-cover-640.webp) |

230pt でもグリッドの末尾から Media の説明まで到達できる。新版の Cover は旧版と異なり画像の中央を残す。Contain の余白と Stretch の枠全体への表示は維持した。画像の中央とクリップ境界は、ギャラリー画像とは別に [#87 の画素試験](https://github.com/ido-bata/aepic/pull/87#issuecomment-8117557748) で検証した。

## 反証条件

条件の定義は [設計 C1–C20](https://github.com/ido-bata/aepic/blob/04b4be4c9668d988cabad99fa8fe9cd151d72772/docs/evidence/2026-12-27-issue-75/host-settings.md#L204-L227) を参照する。

| 条件 | 局所検証の範囲 | 残り |
| --- | --- | --- |
| C1、C4、C6、C7、C18 | テーマ行の切替、全失敗時の代替値、期限経過後の回復 | native と script を組み合わせた色の追従、実機での最大遅延 |
| C2、C5、C13 | `true` / `false` / 不明の区別、未知の返値の降格 | ホスト側例外、警告出力、設定変更時の対応行と実レンダ |
| C3、C8、C12 | 部分入力と独立期限、非表示からの再試行、任意取得失敗と解放回数 | 復帰時の一部失敗から実際の提示まで通した試験 |
| C9、C10、C15、C16 | 保存したラベル・書体が表示パレットや寸法を変更しない。参照色の番号文字は4.5:1以上 | 取得した書体名が空・不正な場合の扱い、実機でのラベル・書体・設定の独立変化 |
| C11、C14、C17 | 画面外で終了後の描画停止と Suite の一度だけの解放を別々に確認 | UI スケール、高速切替、パネル開き直しから DeathHook まで |
| C19 | 画面外でテーマ確定が UI 構築に先行し、同じピクセルを再取得できる | ラベル表だけの変更、変換失敗時の AppKit 提示・インタラクション、同寸法でのメトリクス変更 |
| C20 | 旧マクロの型検査、生成テンプレートの opt-in、17スロット、共通チップの画面外状態 | 無修正生成物で初回表示からレイヤー操作まで。複数選択、0、ロック除外、未選択、実 Undo |

## 候補確定後の検証

1. `release-0-5-0` の候補 SHA とその前提（#80–#82 のマージ、#74 からの差分）を固定し、`mise run validate:release` を実行する。
2. [リリース手順](../release.md)の「registry 依存構成の freeze 前検証」で5 crate を同一候補から構成する。隔離 `CARGO_HOME` で CLI を導入し、`aepic new` を2回実行する。片方だけに生成ガイドの `render_tools` を追加し、両方で `aepic test` と `aepic build`（インストールなし）を実行する。manifest を repin せず、lockfile の出所と checksum を確認する。
3. 固定候補 `b4e3729` と新候補の Labels / Components を幅230/360/640pt、高さ560pt、同じ backing scale・状態・フォントで画面外描画する。長文、混在・ロック・無効・フォーカス、スクロール先、画像の各 fit を比較し、改善・不変・退行を部品ごとに記録する。AE 標準の資料は [参照画像・出典](https://github.com/ido-bata/aepic/blob/04b4be4c9668d988cabad99fa8fe9cd151d72772/docs/evidence/2026-12-27-issue-75/ae-reference.md) と区別し、模擬データの画像を実機と混同しない。
4. [#68](https://github.com/ido-bata/aepic/issues/68) で対象 AE と操作が認定・許可された範囲だけ、[V1–V8](https://github.com/ido-bata/aepic/blob/04b4be4c9668d988cabad99fa8fe9cd151d72772/docs/evidence/2026-12-27-issue-75/verification-plan.md) と標準パネルとの並置を実施する。操作はクリック、解除、Undo、未選択状態維持を Timeline と DOM の両方で照合する。

現時点では独立レビュー待ちの変更があり、統合候補 SHA は未確定。
Starter distribution CI は Linux で隔離 CLI・コード生成・SDK なしの拒否を検証し、macOS では生成物の画面外試験も実行する。Linux での成功は macOS の UI 検証を代替しない。真正 SDK を使った隔離レジストリからの標準 bundle ビルドは、容量条件を満たす macOS 実行先がなく **NOT_RUN**。
実機は操作別の認定記録がなく **BLOCKED**。未実施項目を通過扱いにしない。

## #91 実機非依存の回帰試験（branch `91`）

対象 SHA は `7065b2b`（branch `91` の #91 実装コミット）。`cargo test --workspace` 113 件・生成物の `cargo test` 9 件がすべて合格。以下は「反証条件」表の残り項目に対応する画面外試験で、実機・AppKit の実提示は対象外。

### C3/C8/C18 — 解決から描画までの連鎖

- 再現入力: `HostSettings::resolve_if_due` に初回全失敗 → native 期限のみ成功（script は失敗継続）→ script 期限で両経路成功、を時刻注入。
- 期待差: 部分復帰では native 色だけが snapshot に入り状態は `Degraded` のまま、両経路成功で初めて `Resolved`。期限間は callback が一度も走らない。
- 実測: `aepic-core` `recovery_with_one_failed_path_stays_degraded_until_both_sources_return` が合格。snapshot の色・script.theme・状態を各段階で照合。
- 描画側: `aepic-panel` `resolved_colors_and_theme_name_reach_pixels` で、解決済み snapshot の native 色と script テーマ名が `project_theme` → Offscreen 画素まで到達することを確認（script Light/Dark 反転で画素が変わる）。書体名・ラベル標本・`reduced_contrast`・`allowed_themes` は診断専用で、空・不正値を含め画素と rect が不変（`empty_or_invalid_font_names_stay_diagnostic_and_never_reach_pixels`、`native_and_script_diagnostics_do_not_change_rendered_pixels`）。

### C9/C19 — 画素不変と再配置

- `diagnostic_readings_leave_chip_pixels_and_rects_unchanged`: native 診断値だけを変えた snapshot で、チップ3個の画素バッファと rect が完全一致。
- `label_table_change_recolors_only_the_matching_chip`: labels 参照表の1色だけを変えると、rect は全チップ不変・画素差は該当チップのみ。
- `used_metrics_reach_the_theme_and_relayout` / `row_height_metric_relayouts_rows_between_frames`: 実使用メトリクス（行高・基準書体サイズ）の変更は theme 経由で行高と Y 位置の再配置として画素に現れる。CPUI が同一サイズ内の自動再配置を行わない範囲は、行高メトリクスの明示的差分でのみ検証した。

### C19 — 提示失敗の再試行と入力ゲート

- `aepic-panel/src/presentation.rs` を新設し、frame 結果 → pixels/background 決定 → commit 成否 → retry/入力ゲートを AppKit 非依存の state machine として分離。`panel_view.rs` の実際の提示判定（`with_input_backend` → `accepts_input`、`apply_outcome` → `select`/`settle`、`try_present`）がこの決定層を通る。
- 故障注入7件: 変換失敗後は旧 rect のクリックを遮断（`accepts_input == false`）し、新画像と現背景が揃って commit された時だけ入力復帰。背景が再度変わると stash 済み画素は破棄、resize は stash を捨てるが owed 状態は維持、legacy（背景なし）backend では retry も入力遮断もしない、失敗時は最新画素を再 stash。retry は backend の `retry_image` 再要求のみで action の重複発行経路はない。
- **未確認範囲**: `CALayer.contents` / `backgroundColor` への実 commit、実ウィンドウでのクリック遮断、実 resize は AppKit 実機依存のため未検証。決定層の不変条件のみを保証する。

### C20 + Components — 要求回数と fit 選択 UI

- 生成物（`aepic new`）に `set_layer_locked` invoker を追加し、`tests/smoke.mjs` に `checkLabelCounts` を追加。混在選択（editable 1 + locked 1）で `applied=1 / skipped_locked=1`、全ロックで `applied=0 / skipped_locked=2` を確認し、`layer_labels` の独立 readback でロック層・非選択層のラベル不変を照合する。未選択・不正スロットの拒否は既存試験が担う。UI 側は選択に editable 行が無い間チップを無効化する既存ゲートを維持。
- `catalog.rs` の fit 切替を選択 UI 経由に変更（popup の実クリック）。`fit_modes_switch_through_the_select_ui_at_narrow_widths` が 230pt / 360pt で、スクロールして Media セクションを表示した後に Contain → Stretch → Cover を順に選択し、`catalog_fit_select` / `catalog_fit_preview` の rect と preview 画素が3モードで相互に異なることを確認。fit の直書きには依存しない。

### 残件

- smoke.mjs の新規 `checkLabelCounts` を含む e2e 実行は実 AE セッションが必要で、画面復旧後の #93 残件で実施する。
- AppKit 実提示・実機のテーマ追従・標準パネル比較・実 Undo は #75 / #93 に残る。
