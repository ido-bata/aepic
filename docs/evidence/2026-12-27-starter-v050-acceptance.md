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
| 無修正生成・ガイド拡張 | `bffe10b` の CLI ソースから生成。配布用 manifest を編集せず、両方の `build.rs` のコード生成と Rust 単体試験各6件を確認 | 既存ローカル依存を使った直接コンパイル。隔離レジストリでの依存解決・標準 CLI による bundle 組立は未実施 |
| v0.5.0 の配布依存 | `cargo package --workspace --no-verify --locked --offline` で5 crate を梱包。梱包済みソースからコンパイルした CLI の `new` を実行し、無修正の生成物に対する `cargo metadata --offline --filter-platform aarch64-apple-darwin` が隔離レジストリから4つの aepic 依存すべてを `0.5.0` で解決。`Cargo.lock` の checksum は各 `.crate` と一致 | パッケージ化と依存解決。隔離 `cargo install`、隔離環境での Rust コンパイル、bundle 組立は未実施 |
| 旧 `plugin!` | `examples/layerbatch` のテーマ指定なしの展開を macOS のローカル SDK 型で型検査 | マクロ互換の証拠。旧プラグインを起動していない |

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
macOS 用の全体ビルド・パネル比較は配置判定の容量条件を満たす macOS 実行先がなく **NOT_RUN**。
実機は操作別の認定記録がなく **BLOCKED**。未実施項目を通過扱いにしない。
