# tests/

`smoke.mjs` is the E2E assertion driver for `aepic test --e2e`. It
writes one command per line to the plugin's file protocol trigger —
a run-scoped path under `$TMPDIR/aepic-e2e-run-*/` granted to the AE
launch via the `AE_E2E_TRIGGER` environment variable (the same
variable is set for this script) — and reads `ok`/`err` results back.
Add assertions by appending `cmd(...)` calls — `expectOk(...)` checks
the `ok`/`err` envelope but does not unwrap the payload (parse it out
of the result line yourself). Keep assertions non-intrusive (no focus
stealing).
