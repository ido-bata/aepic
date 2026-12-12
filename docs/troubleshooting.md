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
- それでも不可なら `rust-toolchain.toml` の channel と Bun 安定版を各自導入し、`cargo` / `bun` を直接使う（再現性は低下する）。

## worktree で port / state が衝突する

`scripts/worktree/setup.sh` が branch 由来の `WORKTREE_KEY` と `PORT` を `.worktree.env` に書く。手動で port を変えず、必ず `mise run worktree:setup` を経由する。`target/` は worktree 間で共有しない。

## Skills が fresh clone で揃わない

`skills-lock.json` と `.agents/skills/` は commit 済みのはず。欠けている場合は `bunx skills install`（lock からの restore）を試す。lock と実 file が食い違う場合は `bun scripts/check/skills-lock.mts` で差分を確認する。
