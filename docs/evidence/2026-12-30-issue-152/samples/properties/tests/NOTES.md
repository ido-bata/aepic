# tests/

`smoke.mjs` is the E2E assertion driver for `aepic test --e2e`. It
writes one command per line to the run's trigger path under
`$TMPDIR/aepic-e2e-run-*/` and reads `ok`/`err` results back. The CLI
sets `AE_E2E_TRIGGER` for this script only; it passes the same path to
After Effects as `AE_E2E_TRIGGER_V3_<build>_<hex UTF-8 plugin id>`.
The panel also requires the run-local `<trigger>.owner` record that
the CLI writes after verifying the launched AE generation. This does
not distinguish duplicate panels in that same process. Rebuild the
panel with a framework version that matches the CLI.

The Starter driver allows one outstanding request at a time. It
creates the trigger without overwriting an existing file and accepts
one complete reply line only after the trigger is gone. If a timeout,
unexpected response bytes, or a filesystem error makes the response
uncertain, the driver exits without sending anything else, including
diagnostics or session cleanup. The driver keeps the first response
file open and rejects an observed change in file identity, even if
the replacement is the same size. Replies have no request IDs: these
checks cannot detect every rewrite of the same file between checks
or attribute a forged reply after the pre-send check.

Add assertions by appending `cmd(...)` calls — `expectOk(...)` checks
the `ok`/`err` envelope but does not unwrap the payload (parse it out
of the result line yourself). Keep assertions non-intrusive (no focus
stealing).

The name-input test requires an active comp, not just a recently used
one. The panel must report input focus before clearing, throughout
typing, and before clicking Create. If input cannot be verified and
the response channel is still intact, the driver runs only diagnostics,
the state check, and session cleanup.
Layer label checks require successful layer setup and Undo; catalog and
negative-path checks run only if no earlier assertions failed.

Catalog checks read each widget's current value and rectangle before
sending a single click. They expect the checkbox to toggle, the counter
to increment by one, and reset to clear that same incremented count.
The before and after snapshots show the observed state change; a click
acknowledgment alone does not prove which widget handled it.
