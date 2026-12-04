# aepic

[![CI](https://github.com/ido-bata/aepic/actions/workflows/ci.yml/badge.svg)](https://github.com/ido-bata/aepic/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)

A Rust framework and template foundation for building **Adobe After Effects AEGP dockable-panel plugins** — with the developer experience of `bolt-cep`, applied from day one to native SDK plugins.

`aepic` targets AE tool developers and AI-assisted development teams. It hides environment setup and OS-specific plumbing (`aepic.toml` as the single source of truth, PiPL generation, bundling, signing, install linking, and TypeScript bridging) so a plugin project builds, installs, and verifies itself end to end.

## Status

**Pre-release foundation.** The repository currently provides the development foundation: tooling, documentation, specs, and the first SDK-independent CLI command (`aepic doctor`). Product features — plugin scaffolding, panel runtime, and the TS bridge — are planned for v0.1.0 and tracked in [Issues](https://github.com/ido-bata/aepic/issues). Do not expect `aepic new` / `aepic build` / `aepic test` to work yet.

## Platform support

- **v0.1.0 (PoC):** macOS, Apple Silicon first
- Windows, Universal Binary, notarization, hot reload: post-PoC (see roadmap in the [design document](docs/design/aepic-design-v0.1.md))
- Effect plugins (PF / pixel processing): explicitly out of scope

## Quick start (contributors)

Prerequisites: [mise](https://mise.jdx.dev/) and git. Everything else is pinned by the repository.

```sh
git clone https://github.com/ido-bata/aepic.git
cd aepic
mise install          # installs pinned Rust + Bun toolchains
mise run validate:fast
cargo run -p aepic-cli -- doctor   # or: `aepic doctor` once installed
```

`aepic doctor` reports whether your machine has the Adobe After Effects SDK, an After Effects install, and the helper tools needed for native builds and real-device verification. SDK-dependent builds require a locally obtained After Effects SDK — **the SDK is never bundled with aepic** (see [docs/architecture.md](docs/architecture.md#ae-sdk-resolution)).

## Documentation

- [Architecture](docs/architecture.md) — crate layout, SDK resolution, verification strategy
- [Development guide](docs/development.md) — bootstrap, daily workflow, GitHub delivery model
- [Release plan](docs/release.md) — v0.1.0 scope, release-0-1-0 integration line
- [Specs](docs/specs/) — requirements for Spike A/B/C and the template/CLI milestone
- [ADRs](docs/adr/) — architecture and process decisions
- [Original design document](docs/design/aepic-design-v0.1.md) — preserved requirements source (Japanese)

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) (Japanese). Internal docs, issues, and PRs are maintained in Japanese; this README is the public-facing entry point in English.

## Security

Report vulnerabilities privately — see [SECURITY.md](SECURITY.md).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option. Third-party components keep their own licenses; the Adobe After Effects SDK is not part of this repository (see ADR-0001).
