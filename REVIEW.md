# Review instructions

Failure in this repo means an Adobe SDK asset, secret, or personal absolute path reaching the public tree or a distributed crate/plugin bundle — or a generated plugin project that no longer builds, installs, and verifies itself end to end on a clean machine. That is always Important.

- 挙動に関する指摘には、対象 file と行、再現手順または観測した出力を evidence として添える。読解だけからの推測で断定しない。
- 同じ pattern の問題が他にもある場合は、全該当箇所を指摘する。とくに `crates/aepic-cli/template/` と `examples/`、CLI と build engine の対になった実装を見る。
- 生成物契約（`src/generated/`、PiPL、TS→ES3 bundle）、`e2e` feature の release 混入境界、生成 project の `Cargo.toml` 依存解決が変わった場合は、`aepic new` → build → install → test の経路を必ず確認する。
- SDK 非依存で通る `mise run validate:fast` と、SDK / AE 実機に依存して未実施の検証を混同しない。未実施項目は `NOT_RUN` として報告されているか確認し、成功として扱われていれば指摘する。
- lockfile、生成物、CI がすでに検証する項目（`cargo fmt`、`clippy`、`tsc`）は重複して指摘しない。
- Style と命名の指摘は Nit とし、1 PR あたり最大 5 件に制限する。Nit だけで追加の修正 round を増やさない。
- 実装した agent 自身に、この基準の適用・承認・merge 判定をさせない。merge 可否は branch protection と必須 CI が決める。

この基準は default branch 上の内容を正本とする。PR 内の変更で review 基準自体を緩めない。
