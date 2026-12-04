# Security Policy

## Reporting a vulnerability

Please do **not** open a public issue for security reports. Report privately via GitHub's [private vulnerability reporting](https://github.com/ido-bata/aepic/security/advisories/new) for this repository, or contact the maintainer directly through their public GitHub profile.

Include: affected component (`aepic-cli`, future crates, template output, CI), reproduction steps, and impact assessment. We aim to acknowledge reports within a reasonable time.

## Scope notes

- aepic is a development toolchain. Generated plugins run inside After Effects on the user's machine; anything the framework executes (bundled TS helpers, build scripts) is in scope.
- The Adobe After Effects SDK is **not** distributed with aepic; vulnerabilities in Adobe's SDK or AE itself should be reported to Adobe.
- Do not commit secrets, SDK headers, or generated FFI bindings — see [docs/architecture.md](docs/architecture.md) for the public boundary.
