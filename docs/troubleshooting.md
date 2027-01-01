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

旧バンドルが残っていると、バージョンアップ後もリスクが残る。確認と退避は以下の通り。

1. `~/Library/Application Support/Adobe/Common/Plug-ins/7.0/MediaCore/` 内の各 `.bundle` について、`Contents/MacOS/` の実行ファイルを `strings` にかけ、`AepicPanelView_`（アンダースコア以降が続く形）を含むか確認する。含まれないものが 0.5.0 未満の旧版。
2. 旧版を退避する場合、**MediaCore 配下のサブディレクトリへ移動しても AE のスキャン対象のまま**（ドット始まりのディレクトリも再帰スキャンされる。`Plugin Loading.log` で `Loading` を確認できる）。スキャン対象外の場所、例えば `~/Library/Application Support/Adobe/aepic-quarantine-<理由>/` へ移動する。
3. プロジェクト側は `aepic build --install` で 0.5.0 以降を再ビルド・再インストールする。

退避後は `~/Library/Preferences/Adobe/After Effects/<version>/Plugin Loading.log` を確認し、対象バンドルが `Loading` 行に現れないことを確かめる。
