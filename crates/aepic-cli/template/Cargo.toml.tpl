[package]
name = "{{CRATE_NAME}}"
version = "0.1.0"
edition = "2021"
license = "MIT OR Apache-2.0"
description = "{{PLUGIN_NAME}} — aepic After Effects panel plugin"

[lib]
# rlib enables `cargo test`; the plugin artifact is the cdylib.
crate-type = ["cdylib", "rlib"]

[features]
# Links the cdylib as a Mach-O bundle for AE (`ld -bundle`).
plugin-bundle = ["aepic-sys/sdk-required"]
# Non-intrusive E2E file protocol; never ship this in a release build.
e2e = ["plugin-bundle", "aepic-panel/e2e"]

[dependencies]
# Framework crates resolve from crates.io at the version matching the
# CLI that scaffolded this project (`aepic --version`).
aepic-core = { version = "{{AEPIC_VERSION}}" }
aepic-panel = { version = "{{AEPIC_VERSION}}" }
aepic-sys = { version = "{{AEPIC_VERSION}}" }
cpui = "0.1.0"
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[target.'cfg(target_os = "macos")'.dependencies]

[build-dependencies]
aepic-build = { version = "{{AEPIC_VERSION}}" }

# Standalone project: never absorb into a parent cargo workspace.
[workspace]
