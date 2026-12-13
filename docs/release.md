# Release plan

## 現在の release

- **v0.1.0** — macOS Apple Silicon 優先の PoC。統合線は `release-0-1-0`。
- release PR: `release-0-1-0 -> main`。`main` への merge には explicit user authorization が必要。
- GitHub Milestone `v0.1.0` が release に含める Issue の portfolio view。

## スコープ（PoC 完成条件）

元設計書 §8 の到達点をそのまま維持する:

1. **Spike A** — SDK 解決 + 最小パネル（AEGP_PanelSuite、ヌルレイヤー生成）
2. **Spike B** — CPUI 埋め込み結合（描画・入力・ショートカット透過）
3. **Spike C** — TS ブリッジ + 自動 E2E（3 導線の貫通）
4. **テンプレート & CLI** — `aepic new` → `aepic build --install` → `aepic test` の再現

依存関係と受入条件は各 Issue / [docs/specs/](specs/) が正本。Issue dependency graph が canonical であり、本書は計画の概観を保持する。

## 公開成果物と導入方式

### v0.1.0（git tag リリース、crates.io 非公開）

- **Release artifact**: `release-0-1-0` 上の annotated tag `v0.1.0` + GitHub Release。この tag は公開済みの不変参照であり、内容を変更しない。
- **CLI 導入**: `cargo install --git https://github.com/ido-bata/aepic --tag v0.1.0 aepic-cli`。template は CLI バイナリに埋め込まれるため、導入後に repo checkout は不要。`aepic --version` が導入版を返す。
- **依存解決**: `aepic new` が生成する `Cargo.toml` は framework crates（`aepic-core` / `aepic-panel` / `aepic-sys` / `aepic-build`）を **同一 git tag**（`v<CLI version>`）に pin する。CLI・template・framework の版は tag で一意に対応し、生成プロジェクトは別マシン・別パスへ移動しても `cargo build` が同じ依存を解決する。利用者の絶対パスは manifest に書き込まない。
- **更新**: 新版は新 tag で `cargo install` を再実行。既存プロジェクトは生成時の tag に pin されたまま動き、framework を上げるには `Cargo.toml` の `tag` を更新して `cargo update` する。

### v0.2.0 以降（crates.io 公開予定）

issue #35 により、v0.2.0 から framework crates を crates.io に公開する。

- **公開単位**: `aepic-sys` → `aepic-build` → `aepic-core` → `aepic-panel` → `aepic-cli` の順（依存グラフの leaf から。下流 crate の `cargo publish` 検証は上流が registry に存在しないと完了しない）。
- **名前**: `aepic-core` / `aepic-panel` / `aepic-sys` / `aepic-build` / `aepic-cli`（crates.io API で未登録を確認済み。最終確認は publish 時）。
- **パッケージ内容**: `cargo package --list` で検査済み。SDK・生成 FFI binding・個人パス・秘密情報は含まない。`aepic-cli` は `template/` を crate 内に同梱する（`include_dir` が crate root 外を参照しないよう `crates/aepic-cli/template/` へ移動済み）。e2e 機能は `#[cfg(feature = "e2e")]` で gate され、release binary への混入は `check_release_boundary` が拒否する。
- **依存**: workspace 内 crate は `path + version` 併記で、公開 manifest では version 解決になる。外部依存はすべて crates.io 公開済み版に pin。
- **template の依存解決**: `aepic new` が生成する `Cargo.toml` は **publish 実施と同じ commit で** git+tag から crates.io `version` pin へ切り替える。それ以前に切り替えると未公開 crate を参照して scaffold 直後の `cargo build` が失敗するため、切替は publish runbook の必須 step とする。
- **version**: crates の `version` は release tag の `vX.Y.Z` と一致させる。v0.1.0 は git tag のみで crates.io には公開しない（公開済み tag の内容と crate 内容を一致させられないため。v0.1.0 を crates.io に出す場合は tag 時点の tree から別途 publish が必要）。tag 未作成の間に `cargo install --git --rev <sha>` で開発版を入れた場合、`aepic new` は `tag = "v<version>"` を生成するため、tag が存在しないか旧版を指すと scaffold 直後の build が失敗または旧 framework に pin される。release candidate 期間中の外部検証は生成 `Cargo.toml` の `tag` を検証対象 `rev` に書き換えて行う。
- **Adobe SDK ライセンス境界**: SDK 資産は一切同梱しない（ADR-0001/0003）。`aepic-sys` は利用者環境の SDK を build 時に解決し、SDK 非依存環境では shim で build できる。`aepic doctor` / `AESDK_ROOT` / `~/.config/aepic/config.toml` で各利用者がローカル解決する。SDK 非依存の検証（`cargo build`/`test`、TS パイプライン）は SDK 無し環境でも再現できる。

## リリース手順（release candidate）

1. scope と current SHA を freeze し、候補外 ticket の landing を保留する。
2. 対象 SHA で `mise run validate:release` と、該当する実機検証（AE 実機 E2E、署名・配置確認）を実行する。未実施項目は成功扱いせず記録する。
3. release PR を `release-0-1-0 -> main` で Ready にし、explicit user authorization を得て merge commit で merge する。
4. publication invariant: version tag / GitHub Release 等「何が存在すれば released か」を project-local contract として定義し、provider から再取得して検証する。merge 成功をもって release 完了としない。
5. crates.io 公開する release（v0.2.0 以降）では、tag・GitHub Release に加えて以下を実施する。実公開は explicit user authorization まで留保する。
   - 全 crate の `version` を tag の `vX.Y.Z` と一致させる。
   - template の framework deps を git+tag から crates.io `version` pin へ切り替える commit を publish と同時に landing させる。
   - `cargo publish` を依存順（`aepic-sys` → `aepic-build` → `aepic-core` → `aepic-panel` → `aepic-cli`）で実行する。各 crate の publish 検証 build は上流 crate が registry に存在してから通る。
   - publish 後、隔離環境で `cargo install aepic-cli` → `aepic new` → `aepic test` を再現し、生成 project が crates.io 版 framework で build/test できることを確認する。

## Planning tooling の deviation

標準 profile は release planning に Linear を使うが、本リポジトリは public OSS であり、外部の個人・組織 planning 基盤を必須条件にしない（foundation の OSS 初期条件）。release goal / health / portfolio は GitHub Milestone と [docs/release.md](release.md) で代替し、同等の visibility を GitHub Issue dependency graph と組み合わせて担保する。判断の記録は [ADR-0006](adr/ADR-0006.md)。

## Post-v0.1.0 の拡張候補

元設計書の拡張マイルストーン（日本語 IME、Universal Binary、署名・公証、Windows 対応、ホットリロード）は backlog Issue として登録し、v0.1.0 の完了後に優先度を再評価する。
