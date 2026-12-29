# tests/

`smoke.mjs` is the E2E assertion driver for `aepic test --e2e`. It
writes one command per line to the run's trigger path under
`$TMPDIR/aepic-e2e-run-*/` and reads `ok`/`err` results back. The CLI
sets `AE_E2E_TRIGGER` for this script only; it passes the same path to
After Effects as `AE_E2E_TRIGGER_V2_<build>_<hex UTF-8 plugin id>`.
The panel also requires the run-local `<trigger>.owner` record that
the CLI writes after verifying the launched AE generation. This does
not distinguish duplicate panels in that same process. Rebuild the
panel with a framework version that matches the CLI.
Add assertions by appending `cmd(...)` calls — `expectOk(...)` checks
the `ok`/`err` envelope but does not unwrap the payload (parse it out
of the result line yourself). Keep assertions non-intrusive (no focus
stealing).
