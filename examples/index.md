# Examples

Reference plugins built with aepic, developed as independent projects
(issue #34 acceptance evidence).

- [layerbatch/](layerbatch/) — selected-layer batch operations
  (rename / opacity / keyframe ramp), typed ExtendScript helpers, and a
  background-thread duplicate job. See
  [docs/evidence/2026-12-13-independent-plugin-dx.md](../docs/evidence/2026-12-13-independent-plugin-dx.md)
  for the DX measurements behind it.

`layerbatch/src/generated/` is committed as a snapshot so the project
still type-checks in environments without the TypeScript toolchain
(e.g. `cargo clippy` on a fresh checkout). After editing
`layerbatch/scripts/`, run `bun install` once and rebuild — `build.rs`
regenerates the snapshot, which should be committed again.

Directory notes are named `NOTES.md` and the plugin guide is
`PLUGIN-GUIDE.md` rather than `README.md` / `AGENTS.md`: an `AGENTS.md`
inside the template or an example would collide with this repository's
root dispatcher, and generated projects get their own root `AGENTS.md`
from `crates/aepic-cli/template/AGENTS.md.tpl`.
