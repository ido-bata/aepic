# Local registry proof — registry 依存構成の freeze 前検証（#35）

Date: 2026-12-14
Scope: template が生成する crates.io `version` pin が、publish 前に隔離環境で無修正のまま解決・build できることの証明。

## 結論

`cargo install aepic-cli` → `aepic new` → 無修正 `aepic test` / `aepic build` が、crates.io に未公開の aepic 5 crate を含む local registry のみで完走した。生成 project の `Cargo.lock` は aepic-* 4 crate を `registry+https://github.com/rust-lang/crates.io-index` 由来・checksum 付きで解決しており、publish 時と同じ解決経路を通る。

## 手順と結果

1. `cargo package --workspace --allow-dirty` で 5 crate の `.crate` を生成（`target/package/`）。
2. `.tmp/reg-proof/build_registry.py` で local registry を組立:
   - `Cargo.lock` の registry 依存 341 crate + aepic 5 crate = 計 346 index entries / 346 `.crate` ファイル。
   - transitive deps の index 行は cargo sparse index cache から抽出（cksum は lockfile と照合、一致）。
   - aepic-* の index 行は packaged `Cargo.toml` から生成（`dep:` 構文を含む feature は `features2` へ — `aepic-core` の `e2e = ["dep:serde_json"]` で必要だった）。
3. 隔離 `CARGO_HOME=.tmp/reg-proof/cargo-home` に `[source.crates-io] replace-with` + `[source.local] local-registry` を設定。
4. `cargo install aepic-cli --version 0.2.0` → local registry 経由で解決・build・install 成功。
5. `aepic new scaffold-probe` → 生成 `Cargo.toml` は `aepic-* = { version = "0.2.0" }`（無修正）。
6. `bun install` → `aepic test` → **PASS**（2 tests）。生成 `Cargo.lock` で aepic-build/core/panel/sys 0.2.0 が registry source + checksum 付きで解決されていることを確認。
7. `aepic build` → `dist/Scaffold Probe.bundle` 組立成功。
8. **依存順の逐次検証**: publish 順（`aepic-sys` → `aepic-build` → `aepic-core` → `aepic-panel` → `aepic-cli`）に、各 crate の packaged `.crate` を展開し「その時点で publish 済みの aepic crate のみを含む」filtered local registry + 隔離 `CARGO_HOME` で `cargo metadata` を実行。5 crate すべて resolve OK — `cargo publish` の各 verify build が上流を registry に見つけられることを、手動 repin 無しで再現した。

## 再検証（freeze SHA `9054151` の .crate 群）

review follow-up（PR #43〜#46）統合後の最終 tree で `cargo package --workspace` を
再実行し、local registry を再構成して同手順を再現した:

- `cargo install aepic-cli --version 0.2.0 --force`（隔離 CARGO_HOME）→ 成功
- `aepic new scaffold-probe2` → 無修正 `aepic test` **PASS**
- publish 順の逐次 resolve を新 .crate 群で再実行 → 5 crate 全て OK

## 検証中に見つけて直した問題

- `ProjectConfig::cdylib_path` が `target/` を直書きしており `CARGO_TARGET_DIR` を無視していた。環境変数設定環境（CI・dotfiles 管理）で `aepic build` が cdylib を見失う潜在 bug。`target_dir()` を追加し env を尊重するよう修正（`crates/aepic-cli/src/project.rs`）。

## 残課題（publish 後）

- `examples/layerbatch` は git `rev` pin のまま。動作上の問題はないが、publish 後に `version = "0.2.0"` へ揃えるかは別途判断（example は scaffold 契約の対象外）。
- 実 crates.io への publish は explicit user authorization 待ち（`docs/release.md` 手順）。
