# Troubleshooting

## `aepic doctor` が SDK を見つけられない

確認順:

1. `AESDK_ROOT` が export されているか（`echo $AESDK_ROOT`）。
2. `~/.config/aepic/config.toml` の `[sdk] after_effects` のパスが実在するか。
3. `~/Downloads/AfterEffectsSDK*` に SDK が展開されているか。
4. パスが `Headers/` を含む**親ディレクトリ**を指しているか（例: `.../AfterEffectsSDK_2025` であり `.../Headers` 自体ではない）。

SDK は各自で Adobe から入手する。リポジトリへの同梱はライセンス上できない。

## `cargo build` が SDK 依存クレートで失敗する

`aepic-sys` / `aepic-core` / `aepic-panel` は未実装（Spike A 以降）。現時点で workspace に存在するのは SDK 非依存の `aepic-cli` のみで、`cargo build --workspace` は SDK なしで通る想定。SDK が必要になった時点で `aepic doctor` を先に通す。

## `mise install` が失敗する

- `mise.toml` の tool version が古い場合は `mise upgrade` 後に再試行。
- 社内 proxy / 証明書環境では `MISE_HTTP_CA_CERT` 等の環境変数を確認。
- `--locked` で `core:... is not in the lockfile` が出る場合、user-global の mise config が project lock にない tool を要求している。project の `mise.lock` は変更せず、その tool を `mise install` で個別に導入する（CI は user config を持たないため影響しない）。
- それでも不可なら `rust-toolchain.toml` の channel と Bun 安定版を各自導入し、`cargo` / `bun` を直接使う（再現性は低下する）。

## worktree で port / state が衝突する

`scripts/worktree/setup.sh` が branch 由来の `WORKTREE_KEY` と `PORT` を `.tmp/worktree.env` に書く。手動で port を変えず、必ず `mise run worktree:setup` を経由する。`target/` は worktree 間で共有しない。

`worktree outside project .tmp/worktrees` で失敗する場合、Worktrunk など frontend が root 外に worktree を作っている。user config の `[projects."github.com/ido-bata/aepic"]` に `worktree-path = "{{ repo_path }}/.tmp/worktrees/{{ branch | sanitize }}"` を設定するか、`.tmp/worktrees/` 配下へ移して作り直す。

## Skills が fresh clone で揃わない

`.agents/skills/` は Git 管理外で、`skills-lock.json` と `.gitignore` が committed state。`bunx skills install --frozen-lockfile` で lock から復元する。lock と実体が食い違う場合は `bun scripts/check/skills-lock.mts` が該当 Skill と `computedHash` の差を示す。導入済み Skill を編集した場合は `bunx skills install --force` で戻す。

## aepic 製パネルを複数開くと AE がクラッシュする / 旧バンドルが残っている

aepic 0.5.0 未満でビルドされたプラグインバンドルは、Objective-C クラス名 `AepicPanelView` を全プラグインで共有する。同一 AE プロセス内にそのようなバンドルが2つ以上あり、かつ複数のパネルを同時に開くと、クラス登録の衝突により AE 本体が abort する（#167 で修正・実機再現済み）。0.5.0 以降は `AepicPanelView_<plugin>_<hash>` の一意名が生成されるため、この衝突は起きない。

旧バンドルが残っていると、バージョンアップ後もリスクが残る。CLI や crate のバージョンを上げるだけではインストール済みバンドルは更新されないため、各プロジェクトで `aepic build --install` を実行して 0.5.0 以降を再ビルド・再インストールする必要がある。

### 旧バンドルの識別（誤退避防止のため段階的に判定する）

`~/Library/Application Support/Adobe/Common/Plug-ins/7.0/MediaCore/` 内の各 `.bundle` について、`Contents/MacOS/` の実行ファイルを `strings` または `grep -a` で検査し、以下のいずれかに分類する。**「不明」「非 aepic」に分類されたものは一切変更しない。**

| 分類 | 判定材料 | 対応 |
| --- | --- | --- |
| 新 aepic（0.5.0 以降） | `AepicPanelView_<名前>_<16桁のhex>` 形式の一意クラス名を含む | 変更不要 |
| 旧 aepic の積極的証拠あり | `aepic_panel::panel_view::AepicPanelView` の Rust シンボルパスを含み、かつ `AepicPanelView_` で始まる一意名を含まない。さらに由来の裏付け（自分が aepic でビルドしたプロジェクト、プロジェクトの `Cargo.toml` が aepic 依存を持つ等）がある | 退避候補 |
| 新旧混在・判定矛盾 | 両方のパターンを含むなど、分類が一意に定まらない | 変更せず要調査 |
| 非 aepic | `AepicPanelView` 系の文字列を一切含まない（サードパーティ製プラグイン等） | 変更しない |
| 不明 | 実行ファイルが読めない、`strings` が失敗する、バイナリが想定外の形式 | 変更しない |

「`AepicPanelView_` を含まない＝旧版」という消去法だけでは、非 aepic 製品や検査不能なバイナリを誤って退避し得るため使わない。旧 aepic と積極的に判断できないものはすべて無変更とする。

### 退避の条件と手順

以下を**すべて**満たす場合のみ退避する。1つでも欠ければ変更しない。

- After Effects（全バージョン）が起動していない
- 対象バンドルの由来が確認できる（自分のプロジェクト由来、または上記「旧 aepic の積極的証拠」＋由来の裏付け）
- 上記の分類で「旧 aepic の積極的証拠あり」に該当する

手順:

1. 退避先は MediaCore のスキャン対象外にする。**MediaCore 配下のサブディレクトリ（ドット始まり含む）への移動は無効** — AE は再帰スキャンする（`Plugin Loading.log` で `Loading` を確認できる）。例: `~/Library/Application Support/Adobe/aepic-quarantine-<日付や理由>/`
2. 退避先に同名バンドルが既にある場合は上書きせず、別名または別ディレクトリを使う
3. 移動前に記録を残す: 元のパス、バンドル名、`shasum -a 256` のハッシュ、日時を退避先の `manifest.txt` に保存し、復元手順（同じ場所へ移動し直すだけ）を併記する
4. 移動後、次回 AE 起動時の `~/Library/Preferences/Adobe/After Effects/<version>/Plugin Loading.log` で対象が `Loading` されないことを確認する

### 移行時の生成コードの変化

0.5.0 ではプラグインの生成コード構成が変わっている。`plugin!` マクロが `panel_view:` モジュール引数を取り、`aepic-build` が `src/generated/panel_view.rs`（一意クラス名の `define_panel_view!` 呼び出し）を生成する。`build.rs` が毎回 `src/generated/` を再生成するため通常の再ビルドで更新されるが、`src/` 以下を手で編集している場合は生成物を直接編集しないこと。

詳細は #167 を参照。
