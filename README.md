# aepic

[![CI](https://github.com/ido-bata/aepic/actions/workflows/ci.yml/badge.svg)](https://github.com/ido-bata/aepic/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)

A Rust framework and template foundation for building **Adobe After Effects AEGP dockable-panel plugins** — with the developer experience of `bolt-cep`, applied from day one to native SDK plugins.

`aepic` targets AE tool developers and AI-assisted development teams. It hides environment setup and OS-specific plumbing (`aepic.toml` as the single source of truth, PiPL generation, bundling, signing, install linking, and TypeScript bridging) so a plugin project builds, installs, and verifies itself end to end.

## Status

**v0.2.0 released; v0.3.0 in development.** The published 0.2.x CLI scaffolds a buildable AEGP panel plugin that `aepic build --install` / `aepic test` verify end to end on macOS Apple Silicon. The in-development 0.3.0 line upgrades `aepic new` to a working starter — a layer-label tool plus a live Components catalog of the CPUI widget set. Windows, notarization, and hot reload are post-PoC (see the [design document](docs/aepic-design-v0.1.md)). Development happens on the `release-0-3-0` integration line; see the [release plan](docs/release.md).

## Platform support

- **v0.3.0 (PoC):** macOS, Apple Silicon first
- Windows, Universal Binary, notarization, hot reload: post-PoC (see roadmap in the [design document](docs/aepic-design-v0.1.md))
- Effect plugins (PF / pixel processing): explicitly out of scope

## Quick start (plugin developers)

Prerequisites: Rust (stable), [Bun](https://bun.sh/) or Node.js, and After Effects installed. The Adobe After Effects SDK is resolved locally by `aepic doctor` — **it is never bundled**.

Install the CLI from crates.io (no repo checkout needed):

```sh
cargo install aepic-cli
aepic --version    # 0.2.x — the CLI, template, and framework share one version
```

Scaffold and verify a project (published 0.2.x flow):

```sh
aepic new my-plugin          # scaffold from the template embedded in the CLI
cd my-plugin
bun install                  # provides tsc / esbuild / types-for-adobe
aepic build --install        # TS check → ES3 bundle → stubs → .bundle → MediaCore
aepic test                   # unit tests, no AE required
```

The generated `Cargo.toml` pins the framework crates (`aepic-core`, `aepic-panel`, `aepic-sys`, `aepic-build`) to the crates.io version matching the CLI that created it, so a project keeps resolving its dependencies after it is moved to another machine or path — no absolute paths are written into the manifest.

The generated project carries its own `AGENTS.md` explaining the editable surface, the three integration routes (CPUI state / direct AEGP / typed ExtendScript bridge), and the verification commands.

### Upcoming: v0.3.0 (not yet on crates.io)

The 0.3.0 line changes what `aepic new` scaffolds. The generated project opens on a working **layer-label tool**: select layers in the AE timeline and click a label chip to tag them all in one undoable step. A second **Components** view is a live catalog of the CPUI widgets the project can use — auto-fit grids, a bundled sample image (contain/stretch/cover), and interactive controls with disabled and empty states. Both live in the generated source (`src/ui.rs`, `src/catalog.rs`); the generated `AGENTS.md` maps every file to its role and explains how to remove the catalog when you don't need it.

In 0.3.0, `aepic test --e2e` refuses to start while AE is running. Use a disposable session for `tests/smoke.mjs` and never distribute the test build. Until 0.3.0 is published, use the [isolated registry procedure](docs/release.md#registry-依存構成の-freeze-前検証隔離-local-registry) to resolve the starter's unpublished dependencies.

## Quick start (contributors)

Prerequisites: [mise](https://mise.jdx.dev/) and git. Everything else is pinned by the repository.

```sh
git clone https://github.com/ido-bata/aepic.git
cd aepic
mise install                          # installs pinned Rust + Bun toolchains
bunx skills install --frozen-lockfile # restores the project agent skills
mise run validate:fast
cargo run -p aepic-cli -- doctor      # or: `aepic doctor` once installed
```

`aepic doctor` reports whether your machine has the Adobe After Effects SDK, an After Effects install, and the helper tools needed for native builds and real-device verification. SDK-dependent builds require a locally obtained After Effects SDK — **the SDK is never bundled with aepic** (see [docs/architecture.md](docs/architecture.md#ae-sdk-の解決非同梱)).

## Documentation

- [Architecture](docs/architecture.md) — crate layout, SDK resolution, verification strategy
- [API reference](docs/api-reference.md) — public safe-API surface (`AeContext`, model types, TS bridge, CLI)
- [AE API matrix](docs/ae-api-matrix.md) — AEGP capability coverage and known gaps
- [Development guide](docs/development.md) — bootstrap, daily workflow, GitHub delivery model, worktrees, agent skills
- [Release plan](docs/release.md) — current release scope, integration line and release procedure
- [Specs](docs/specs/) — requirements for Spike A/B/C and the template/CLI milestone
- [ADRs](docs/adr/) — architecture and process decisions
- [Original design document](docs/aepic-design-v0.1.md) — preserved requirements source (Japanese)

## Agent development

Work in this repository is largely agent-driven. [AGENTS.md](AGENTS.md) is the dispatcher that routes to the project skills, and [REVIEW.md](REVIEW.md) is the review baseline used for every pull request. Resuming interrupted work starts from the Issue, PR, branch and committed docs rather than from a conversation; see the recovery entry point in [AGENTS.md](AGENTS.md#復旧の入口).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) (Japanese). Internal docs, issues, and PRs are maintained in Japanese; this README is the public-facing entry point in English.

## Security

Report vulnerabilities privately — see [SECURITY.md](SECURITY.md).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option. Third-party components keep their own licenses; the Adobe After Effects SDK is not part of this repository (see ADR-0001).
