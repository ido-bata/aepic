# tests/

`smoke.mjs` is the E2E assertion driver for `aepic test --e2e`. It
writes one command per line to the run's trigger path and reads
`ok`/`err` results back. The CLI sets `AE_E2E_TRIGGER` for this script
only; it passes the same path to After Effects as
`AE_E2E_TRIGGER_V2_<build>_<hex UTF-8 plugin id>`. Rebuild the panel
with a framework version that matches the CLI's binding. Add assertions
with `cmd(...)` and check the response with `expectOk(...)`.
