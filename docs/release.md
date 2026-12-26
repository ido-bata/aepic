# Release plan

## 現在の release

- **v0.3.0（RC 統合中）** — Starter Experience: `aepic new` が実用 layer-label App と動作する Components catalog を生成。統合線は `release-0-3-0`。正本 spec は [specs/starter-experience.md](specs/starter-experience.md)。
- release PR: `release-0-3-0 -> main`（Draft PR #59）。`main` への merge と crates.io 公開には explicit user authorization が必要。
- GitHub Milestone `v0.3.0` が release に含める Issue の portfolio view（#54 親、#55/#56/#57 子、関連 #52）。scope と候補 SHA の freeze は release PR body に記録する。
- 公開済みの release: **v0.2.0**（crates.io 公開 + tag + GitHub Release）、**v0.1.0**（git tag のみ）。tag と GitHub Release は不変参照であり、内容を変更しない。

### 前回 release（v0.2.0、公開済み）

- macOS Apple Silicon 優先の PoC + crates.io 公開。統合線は `release-0-2-0`、release PR #42。crates は crates.io に公開済みで、version pin の生成 `Cargo.toml` が利用者環境でそのまま解決される。

## スコープ（PoC 完了条件、v0.1.0〜v0.2.0）

元設計書 §8 の到達点をそのまま維持する:

1. **Spike A** — SDK 解決 + 最小パネル（AEGP_PanelSuite、ヌルレイヤー生成）
2. **Spike B** — CPUI 埋め込み結合（描画・入力・ショートカット透過）
3. **Spike C** — TS ブリッジ + 自動 E2E（3 導線の貫通）
4. **テンプレート & CLI** — `aepic new` → `aepic build --install` → `aepic test` の再現

v0.3.0 の追加 scope は Milestone `v0.3.0` の Issue が正本。依存関係と受入条件は各 Issue / [docs/specs/](specs/) が正本であり、Issue dependency graph が canonical で、本書は計画の概観を保持する。

## 公開成果物と導入方式

### v0.1.0（git tag リリース、crates.io 非公開）

- **Release artifact**: `release-0-1-0` 上の annotated tag `v0.1.0` + GitHub Release。この tag は公開済みの不変参照であり、内容を変更しない。
- **CLI 導入**: `cargo install --git https://github.com/ido-bata/aepic --tag v0.1.0 aepic-cli`。template は CLI バイナリに埋め込まれるため、導入後に repo checkout は不要。`aepic --version` が導入版を返す。
- **依存解決**: `aepic new` が生成する `Cargo.toml` は framework crates（`aepic-core` / `aepic-panel` / `aepic-sys` / `aepic-build`）を **同一 git tag**（`v<CLI version>`）に pin する。CLI・template・framework の版は tag で一意に対応し、生成プロジェクトは別マシン・別パスへ移動しても `cargo build` が同じ依存を解決する。利用者の絶対パスは manifest に書き込まない。
- **更新**: 新版は新 tag で `cargo install` を再実行。既存プロジェクトは生成時の tag に pin されたまま動き、framework を上げるには `Cargo.toml` の `tag` を更新して `cargo update` する。

### v0.2.0（crates.io 公開 + git tag）

- **Release artifact**: 5 crate の crates.io publish + `release-0-2-0` 上の annotated tag `v0.2.0` + GitHub Release。tag は公開済みの不変参照であり、内容を変更しない。
- **CLI 導入**: `cargo install aepic-cli`。template は CLI バイナリに埋め込まれるため、導入後に repo checkout は不要。`aepic --version` が導入版を返す。crates.io 公開前の release candidate 検証では `cargo install --git https://github.com/ido-bata/aepic --rev <freeze SHA> aepic-cli` を使う（生成 project の `version` pin は publish まで解決できない — 下記「registry 依存構成の freeze 前検証」）。

issue #35 により、v0.2.0 から framework crates を crates.io に公開する。

- **公開単位**: `aepic-sys` → `aepic-build` → `aepic-core` → `aepic-panel` → `aepic-cli` の順（依存グラフの leaf から。下流 crate の `cargo publish` 検証は上流が registry に存在しないと完了しない）。
- **名前**: `aepic-core` / `aepic-panel` / `aepic-sys` / `aepic-build` / `aepic-cli`（crates.io API で未登録を確認済み。最終確認は publish 時）。
- **パッケージ内容**: `cargo package --list` で検査済み。SDK・生成 FFI binding・個人パス・秘密情報は含まない。`aepic-cli` は `template/` を crate 内に同梱する（`include_dir` が crate root 外を参照しないよう `crates/aepic-cli/template/` へ移動済み）。e2e 機能は `#[cfg(feature = "e2e")]` で gate され、release binary への混入は `check_release_boundary` が拒否する。
- **依存**: workspace 内 crate は `path + version` 併記で、公開 manifest では version 解決になる。外部依存はすべて crates.io 公開済み版に pin。
- **template の依存解決**: `aepic new` が生成する `Cargo.toml` は crates.io `version` pin（`aepic-* = { version = "<CLI version>" }`、caret req）で framework crates を解決する。v0.1.0 の git+tag pin からの切替は **freeze 前に確定済み**（publish runbook の step ではない）。公開前の scaffold 検証は crates.io に存在しない crate を解決できないため、隔離 local registry（下記「registry 依存構成の freeze 前検証」）で行う。
- **version**: crates の `version` は release tag の `vX.Y.Z` と一致させる。v0.1.0 は git tag のみで crates.io には公開しない（公開済み tag の内容と crate 内容を一致させられないため。v0.1.0 を crates.io に出す場合は tag 時点の tree から別途 publish が必要）。tag 未作成の間に `cargo install --git --rev <sha>` で開発版を入れた場合、`aepic new` は crates.io `version = "<version>"` を生成するため、**該当 version が crates.io に存在しない間は scaffold 直後の `cargo build` が失敗する**。これは意図した fail-loud であり、開発版 CLI の scaffold 検証は隔離 local registry を使う（下記）。
- **Adobe SDK ライセンス境界**: SDK 資産は一切同梱しない（ADR-0001/0003）。`aepic-sys` は利用者環境の SDK を build 時に解決し、SDK 非依存環境では shim で build できる。`aepic doctor` / `AESDK_ROOT` / `~/.config/aepic/config.toml` で各利用者がローカル解決する。SDK 非依存の検証（`cargo build`/`test`、TS パイプライン）は SDK 無し環境でも再現できる。

## リリース手順（release candidate）

1. scope と current SHA を freeze し、候補外 ticket の landing を保留する。
2. `git diff --name-status main...release-x-y-z` で差分を棚卸しし、一時検証 script・生 log・作業中 screenshot が混入していないことを確認する。恒久保持する証跡だけを残し、保持理由と owner を記録する（[証跡 lifecycle](development.md#一時-artifact-と証跡の-lifecycle)）。
3. 対象 SHA で `mise run validate:release` と、該当する実機検証（AE 実機 E2E、署名・配置確認、v0.3.0 では生成物の実画面証跡）を実行する。未実施項目は成功扱いせず `NOT_RUN` として記録する。GUI を伴う受入は、認定済みの非干渉経路がある場合だけ agent が実行し、無い場合はヒトが実施する（[AGENTS.md](../AGENTS.md#gui-を伴うデバッグ動作確認)）。
4. release PR（`release-0-3-0 -> main`）を Ready にし、`main` へ向く PR の review は default branch の [REVIEW.md](../REVIEW.md) を基準に行う。explicit user authorization を得て merge commit で merge する。
5. publication invariant: version tag / GitHub Release 等「何が存在すれば released か」を project-local contract として定義し、provider から再取得して検証する。merge 成功をもって release 完了としない。
6. crates.io 公開する release（v0.2.0 以降）では、tag・GitHub Release に加えて以下を実施する。実公開は explicit user authorization まで留保する。
   - 全 crate の `version` を tag の `vX.Y.Z` と一致させる。
   - `cargo publish` を依存順（`aepic-sys` → `aepic-build` → `aepic-core` → `aepic-panel` → `aepic-cli`）で実行する。各 crate の publish 検証 build は上流 crate が registry に存在してから通る。
   - publish 後、隔離環境で `cargo install aepic-cli` → `aepic new` → `aepic test` を再現し、生成 project が crates.io 版 framework で build/test できることを確認する。

### Starter の監督下受入

`bun scripts/check/starter-acceptance.mts normal` と `bun scripts/check/starter-acceptance.mts e2e` は別々に判定する。どちらも [#68](https://github.com/ido-bata/aepic/issues/68) の上流接続前は配置せず `BLOCKED`（終了値 2）を返す。`mise run validate:release` に含む fake 試験は操作順と失敗時の復元だけを検証し、実機の合格には数えない。

| 対象 | 配置前に必要な許可と確認 |
| --- | --- |
| 共通 | 候補 SHA・署名済み bundle・専有対象の一致、配置、起動、読込確認、テスト開始・fixture 作成、DOM 観測、終了、所有物の復元 |
| 通常版 | 対象限定撮影、パネル入力、スクロール、リサイズ、Timeline 観測、Undo。各幅の実画像と操作前後・Undo 後の全層を #54 で照合 |
| E2E 版 | 専用の一時ファイル、ready の識別子と build hash の一致、プロトコル入力、`key_os` の個別承認。通常版の画面証拠には使わない |

上流の [実行境界](https://github.com/ido-bata/ae-a8n/issues/636) と [公開入口](https://github.com/ido-bata/ae-a8n/issues/675) が専有ディレクトリと操作権限を保証し、対象変化や応答不明時は再送せず停止する。終了・プロトコルファイル回収を確認してから配置を戻す。確認不能なら `CLEANUP_PENDING` として上流で隔離し、再利用しない。設定変更は許可対象外。

開発用 `aepic test --e2e` は代替入口ではない。同名配置の置換後にも起動拒否があり、App Nap 設定の変更と復元を試み、`open -g` と OS 入力を使う。AE の終了や配置の復元は保証しない。

### registry 依存構成の freeze 前検証（隔離 local registry）

template が crates.io `version` pin を生成する以上、公開前に「publish 済み manifest が正しく解決されるか」を crates.io 抜きで証明する必要がある。以下の手順で local registry を組み、手動 repin 無しの install→new→build/test を再現する（v0.2.0 で実施済み）:

1. `cargo package --workspace` で 5 crate の `.crate` を生成する。
2. local registry ディレクトリを構成する: 直下に全 `.crate`（transitive deps を含む）を置き、`index/` に remote index と同形式の JSON 行を shard 配置する（`config.json` は local-registry source では不要）。transitive deps の index 行は cargo の sparse index cache（`~/.cargo/registry/index/*/.cache/`）から該当 version の行を抽出して使うと publish 時と同一の metadata になる。aepic-* 5 crate 分は packaged `Cargo.toml` から生成する（`dep:` 構文を含む feature は `features2` へ）。
3. 検証用 `CARGO_HOME`（例: `.tmp/runs/<attempt-id>/cargo-home`）の `config.toml` に `[source.crates-io] replace-with = "local"` + `[source.local] local-registry = "<dir>"` を書き、隔離環境を作る。
4. 隔離 `CARGO_HOME` で `cargo install aepic-cli`（local registry 経由で .crate を解決・build）→ `aepic new <dir>` → 生成 project は無修正のまま `cargo build` / `aepic test` が local registry の `aepic-*: <CLI version>` で解決・build できることを確認する。

## Planning tooling の deviation

標準 profile は release planning に Linear を使うが、本リポジトリは public OSS であり、外部の個人・組織 planning 基盤を必須条件にしない（foundation の OSS 初期条件）。release goal / health / portfolio は GitHub Milestone と [docs/release.md](release.md) で代替し、同等の visibility を GitHub Issue dependency graph と組み合わせて担保する。判断の記録は [ADR-0006](adr/ADR-0006.md)。

## Post-v0.1.0 の拡張候補

元設計書の拡張マイルストーン（日本語 IME、Universal Binary、署名・公証、Windows 対応、ホットリロード）は backlog Issue として登録し、v0.1.0 の完了後に優先度を再評価する。
