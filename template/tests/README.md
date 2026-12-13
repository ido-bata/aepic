# tests/

`smoke.mjs` is the E2E assertion driver for `aepic test --e2e`. It
writes one command per line to the plugin's file protocol trigger
(`$TMPDIR/aepic-e2e.trigger`, override with `AE_E2E_TRIGGER`) and reads
`ok`/`err` results back. Add assertions by appending `send(...)` /
`expectOk(...)` calls; keep them non-intrusive (no focus stealing).
