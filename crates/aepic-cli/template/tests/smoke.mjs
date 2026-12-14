// E2E assertions for `aepic test --e2e` — drives the plugin's file
// protocol and checks *falsifiable* results on real After Effects.
//
// Assertion routes (per the release-readiness contract):
//   A — UI input state changes: real `click`/`key` injection at the
//       PanelBackend level changes CPUI state observable via `state`.
//   B — AEGP operation + independent AE-side observation: plugin-side
//       operations are confirmed through the ExtendScript DOM
//       (`ae_counts`, `comp_layer_count`, `comp_layer_names`), a
//       different API surface than the AEGP calls under test.
//   C — typed TS bridge result + real AE state: generated `scripts::*`
//       stubs return typed values *and* the ExtendScript DOM confirms
//       the effect inside AE.
//   shortcut — `key_os z cmd` posts a real OS-level CGEvent into AE's
//       event stream (menu key equivalents resolve there), and must
//       revert a real operation (verified via `comp_layer_count`).
//
// Injection-point honesty: `click`/`key` inject at the PanelBackend /
// CPUI dispatch level (in-process) — they exercise CPUI hit-testing,
// action handlers, AEGP calls and responder-chain forwarding, but stop
// below menu key equivalents. `key_os` posts a CGEvent into AE's own
// event stream (`NSApp.sendEvent`), the level where Cmd+Z resolves to
// AE's Undo command — use it for shortcut assertions.
//
// Usage: node tests/smoke.mjs [project-dir]
// Env:   AE_E2E_TRIGGER overrides the trigger path (must match the
//        plugin's; default $TMPDIR/aepic-e2e-<plugin id>.trigger).

import { writeFileSync, existsSync, openSync, readSync, closeSync, fstatSync } from 'node:fs';
import { join } from 'node:path';

const trigger = process.env.AE_E2E_TRIGGER
  ?? join(process.env.TMPDIR ?? '/tmp', 'aepic-e2e.trigger');
const result = trigger + '.result';

const FIRST_TIMEOUT_MS = 90_000; // AE launch + plugin load + panel open
const CMD_TIMEOUT_MS = 15_000;
const POLL_TIMEOUT_MS = 10_000;

let offset = 0;
let failures = 0;

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function waitLine(timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (existsSync(result)) {
      const size = fstatSync(openSync(result, 'r')).size;
      if (size > offset) {
        const fd = openSync(result, 'r');
        const buf = Buffer.alloc(size - offset);
        readSync(fd, buf, 0, buf.length, offset);
        closeSync(fd);
        offset = size;
        const line = buf.toString('utf8').trim();
        if (line) return line;
      }
    }
    await sleep(200);
  }
  return null;
}

async function cmd(line, timeoutMs = CMD_TIMEOUT_MS) {
  writeFileSync(trigger, line + '\n');
  const res = await waitLine(timeoutMs);
  if (res === null) {
    console.log(`FAIL  ${line}  (timeout)`);
    failures++;
    return null;
  }
  console.log(`      ${line}  ->  ${res}`);
  return res;
}

function expectOk(res, label) {
  if (res === null) return false;
  if (!res.startsWith('ok ')) {
    console.log(`FAIL  ${label}: expected ok, got ${res}`);
    failures++;
    return false;
  }
  return true;
}

function payload(res) {
  return res.startsWith('ok ') ? res.slice(3) : null;
}

async function state() {
  const res = await cmd('state');
  if (!expectOk(res, 'state')) return null;
  try {
    return JSON.parse(payload(res));
  } catch {
    console.log('FAIL  state payload is not JSON');
    failures++;
    return null;
  }
}

async function invoke(name, args) {
  const line = args === undefined ? `invoke ${name}` : `invoke ${name} ${JSON.stringify(args)}`;
  const res = await cmd(line);
  if (!expectOk(res, `invoke ${name}`)) return null;
  try {
    return JSON.parse(payload(res));
  } catch {
    console.log(`FAIL  ${name} payload is not JSON: ${payload(res)}`);
    failures++;
    return null;
  }
}

function center(rect) {
  return { x: Math.round(rect.x + rect.w / 2), y: Math.round(rect.y + rect.h / 2) };
}

// Polls an invoker until `pred` holds or the timeout expires.
async function pollInvoke(name, pred, args, timeoutMs = POLL_TIMEOUT_MS) {
  const deadline = Date.now() + timeoutMs;
  let last = null;
  while (Date.now() < deadline) {
    last = await invoke(name, args);
    if (last !== null && pred(last)) return last;
    await sleep(400);
  }
  console.log(`FAIL  ${name} did not satisfy predicate (last: ${JSON.stringify(last)})`);
  failures++;
  return null;
}

// --- session safety --------------------------------------------------------

// session_begin: refuses to touch a project that already has content.
{
  const res = await cmd('invoke session_begin', FIRST_TIMEOUT_MS);
  if (expectOk(res, 'invoke session_begin')) {
    console.log('PASS  session_begin (safe fixture)');
  }
}

// Baseline AE-side observation before any test mutation.
const baseCounts = await invoke('ae_counts');
if (baseCounts === null) {
  console.log('FAIL  cannot observe AE state; aborting');
  process.exit(1);
}
console.log(`PASS  ae_counts baseline -> ${JSON.stringify(baseCounts)}`);

// --- route C: typed TS result + real AE state ------------------------------

// new_comp: typed stub result, then independent DOM observation.
{
  const res = await invoke('new_comp', { name: 'E2E Comp', width: 320, height: 240, duration: 10 });
  if (res !== null) {
    if (res.created_comp === true) console.log('PASS  new_comp typed result');
    else {
      console.log(`FAIL  new_comp payload: ${JSON.stringify(res)}`);
      failures++;
    }
  }
  const counts = await invoke('ae_counts');
  if (
    counts !== null &&
    counts.items === baseCounts.items + 1 &&
    counts.comps === baseCounts.comps + 1
  ) {
    console.log(`PASS  ae_counts observed new comp -> ${JSON.stringify(counts)}`);
  } else {
    console.log(`FAIL  ae_counts after new_comp: ${JSON.stringify(counts)} (expected items=${baseCounts.items + 1}, comps=${baseCounts.comps + 1})`);
    failures++;
  }
}

// --- route A: UI input state changes ----------------------------------------

// Wait for published widget rects (empty on the first rendered frame).
let snap = null;
{
  const deadline = Date.now() + CMD_TIMEOUT_MS;
  while (Date.now() < deadline) {
    snap = await state();
    const r = snap?.rects?.name_input;
    if (r && r.w > 0 && r.h > 0) break;
    await sleep(300);
  }
}
if (snap === null || !(snap.rects?.name_input?.w > 0)) {
  console.log('FAIL  state never published widget rects');
  failures++;
} else {
  console.log(`PASS  state publishes widget rects -> ${JSON.stringify(snap.rects)}`);

  // Click the name input to focus it, clear any persisted value (panel
  // state survives across AE sessions), then type a layer name one key
  // at a time — each `key` command is one keyDown through the real path.
  const inputRect = center(snap.rects.name_input);
  await cmd(`click ${inputRect.x} ${inputRect.y}`);
  // Clear any persisted value (panel state survives across AE
  // sessions): select-all + delete, then verify via `state`.
  await cmd('key a cmd');
  await cmd('key backspace');
  const residue = (await state())?.layer_name ?? '';
  if (residue.length > 0) {
    await cmd('key end');
    for (let i = 0; i < residue.length + 2; i++) {
      await cmd('key backspace');
    }
  }
  const layerName = 'e2e-null';
  let typed = true;
  for (const ch of layerName) {
    const res = await cmd(`key ${ch}`);
    if (res === null || !res.startsWith('ok')) typed = false;
  }
  const after = await state();
  if (typed && after?.layer_name === layerName) {
    console.log(`PASS  typed layer name via key path -> "${after.layer_name}"`);
  } else {
    console.log(`FAIL  layer_name after typing: ${JSON.stringify(after?.layer_name)} (expected "${layerName}")`);
    failures++;
  }
}

// --- route B: AEGP op + independent AE-side observation --------------------

// Click "Create Null Layer": CPUI action -> AEGP -> real layer. The
// ExtendScript DOM (not the AEGP API under test) confirms the layer.
const layersBefore = await invoke('comp_layer_count');
if (snap?.rects?.create_button?.w > 0 && layersBefore !== null && layersBefore.layers >= 0) {
  const btn = center(snap.rects.create_button);
  await cmd(`click ${btn.x} ${btn.y}`);
  const created = await pollInvoke(
    'comp_layer_count',
    (v) => v.layers === layersBefore.layers + 1
  );
  if (created !== null) {
    const names = await invoke('comp_layer_names');
    if (names !== null && names.names.split(';').includes('e2e-null')) {
      console.log(`PASS  create_null via UI click -> layer observed in AE (${names.names})`);
    } else {
      console.log(`FAIL  layer names after create: ${JSON.stringify(names)}`);
      failures++;
    }
  }
} else {
  console.log('FAIL  comp_layer_count baseline unavailable');
  failures++;
}

// Same operation through the named-invoker route.
{
  const res = await invoke('create_null', { name: 'E2E Invoker' });
  if (res !== null && res.created === 'E2E Invoker') {
    console.log('PASS  create_null invoker typed result');
  }
  const layers = await pollInvoke(
    'comp_layer_count',
    (v) => layersBefore !== null && v.layers === layersBefore.layers + 2
  );
  if (layers !== null) console.log('PASS  invoker-created layer observed in AE');
}

// Typed bridge with richer I/O: nested nullable object return and an
// array parameter, both through the generated stubs.
{
  const info = await invoke('comp_info');
  if (
    info !== null &&
    info.name === 'E2E Comp' &&
    info.width === 320 &&
    info.height === 240 &&
    typeof info.layerCount === 'number' &&
    info.layerCount >= 2
  ) {
    console.log(`PASS  comp_info nested object (${info.name} ${info.width}x${info.height}, ${info.layerCount} layers)`);
  } else {
    console.log(`FAIL  comp_info payload: ${JSON.stringify(info)}`);
    failures++;
  }
  const byName = await invoke('layers_by_name', { names: ['e2e-null', 'E2E Invoker'] });
  // Results come back in comp stack order (top layer first): 'E2E
  // Invoker' was created after 'e2e-null', so it sits above it.
  if (byName !== null && byName.names === 'E2E Invoker;e2e-null') {
    console.log('PASS  layers_by_name array param');
  } else {
    console.log(`FAIL  layers_by_name payload: ${JSON.stringify(byName)}`);
    failures++;
  }
}

// --- shortcut: real undo through OS-level delivery --------------------------

// `key z cmd` (PanelBackend level) stops at the responder chain and
// cannot reach menu key equivalents; `key_os` posts a CGEvent into
// AE's event stream where Cmd+Z resolves to the real Undo command.
// Verified by independent DOM observation of the layer count.
{
  await cmd('key tab');
  const target = layersBefore !== null ? layersBefore.layers + 1 : null;
  if (target !== null) {
    await cmd('key_os z cmd');
    const undone = await pollInvoke('comp_layer_count', (v) => v.layers === target);
    if (undone !== null) {
      console.log('PASS  cmd+z undid the AEGP layer creation (real AE undo)');
    }
  }
}

// --- layer labels: UI apply + independent AE-side readback ------------------
//
// The remaining layer is 'e2e-null' (the invoker-created layer was undone
// above). Selection is driven through the `select_layers` invoker; the
// label itself is applied by a real `click` on the published chip rect,
// then confirmed through the ExtendScript DOM (`layer_labels`), a
// different API surface than the AEGP calls under test.

// Negative paths first: invalid slot and empty selection must fail
// before any AE mutation.
{
  const bad = await cmd('invoke apply_label {"label":99}');
  if (bad?.startsWith('err ')) console.log('PASS  apply_label rejects invalid slot');
  else { console.log(`FAIL  apply_label invalid slot: ${bad}`); failures++; }

  await invoke('select_layers', { names: [] });
  const none = await cmd('invoke apply_label {"label":3}');
  if (none?.startsWith('err ')) console.log('PASS  apply_label rejects empty selection');
  else { console.log(`FAIL  apply_label empty selection: ${none}`); failures++; }
}

// Select 'e2e-null' and wait for the panel's polled snapshot to show it.
{
  const sel = await invoke('select_layers', { names: ['e2e-null'] });
  if (sel?.selected === 1) console.log('PASS  select_layers invoker');
  else { console.log(`FAIL  select_layers: ${JSON.stringify(sel)}`); failures++; }

  let snap2 = null;
  const deadline = Date.now() + POLL_TIMEOUT_MS;
  while (Date.now() < deadline) {
    snap2 = await state();
    if (snap2?.layers?.length === 1 && snap2.layers[0].name === 'e2e-null') break;
    await sleep(300);
  }
  const chip = snap2?.rects?.label_7;
  if (!(snap2?.layers?.length === 1) || !(chip?.w > 0)) {
    console.log(`FAIL  selection/chip not published: ${JSON.stringify(snap2?.layers)} ${JSON.stringify(chip)}`);
    failures++;
  } else {
    console.log('PASS  panel snapshot shows selected layer + label chips');

    // Baseline label via the independent DOM readback (`name=label;...`).
    const before = await invoke('layer_labels');
    const beforeEntry = before?.labels
      ?.split(';')
      .find((e) => e.startsWith('e2e-null='));
    const beforeLabel = beforeEntry?.split('=')[1];

    // Click label chip 7 — real CPUI hit-test -> apply to selection.
    const c = center(chip);
    await cmd(`click ${c.x} ${c.y}`);

    const after = await pollInvoke(
      'layer_labels',
      (v) => v.labels === 'e2e-null=7'
    );
    if (after !== null) {
      console.log('PASS  label 7 applied via UI click (ExtendScript readback)');
    }

    // Panel snapshot agrees (same AEGP read path, but proves the UI
    // state the user sees). `state` is a protocol verb, not an invoker,
    // so poll it directly.
    {
      let saw = false;
      const deadline2 = Date.now() + POLL_TIMEOUT_MS;
      while (Date.now() < deadline2) {
        const s = await state();
        if (s?.layers?.[0]?.label === 7) { saw = true; break; }
        await sleep(300);
      }
      if (saw) console.log('PASS  panel snapshot reflects label 7');
      else { console.log('FAIL  panel snapshot never showed label 7'); failures++; }
    }

    // One Cmd+Z (OS-level) must revert the whole batch in a single undo.
    await cmd('key_os z cmd');
    const undone = await pollInvoke(
      'layer_labels',
      (v) => v.labels === `e2e-null=${beforeLabel}`
    );
    if (undone !== null) {
      console.log(`PASS  single undo reverted label batch (back to ${beforeLabel})`);
    }
  }
}

// --- components catalog ----------------------------------------------------
//
// The catalog is a second top-level view behind the segmented nav. We
// drive it entirely through published widget rects: switch views, then
// click a checkbox and a button and read the widget state back from the
// `state` snapshot. No AE objects are touched by this section.

{
  const waitView = async (name) => {
    const deadline = Date.now() + POLL_TIMEOUT_MS;
    while (Date.now() < deadline) {
      const s = await state();
      if (s?.view === name) return s;
      await sleep(300);
    }
    return null;
  };
  const clickRect = async (key) => {
    const deadline = Date.now() + POLL_TIMEOUT_MS;
    while (Date.now() < deadline) {
      const s = await state();
      const r = s?.rects?.[key];
      if (r?.w > 0) {
        const c = center(r);
        await cmd(`click ${c.x} ${c.y}`);
        return true;
      }
      await sleep(300);
    }
    return false;
  };

  const snap = await state();
  if (snap?.view !== 'labels') {
    console.log(`FAIL  expected labels view, got ${snap?.view}`);
    failures++;
  } else {
    console.log('PASS  default view is labels');
  }

  if (await clickRect('nav_components')) {
    const s = await waitView('components');
    if (s !== null) {
      console.log('PASS  nav switches to components catalog');
      // Fresh catalog rects must be published for this view.
      if ((await state())?.rects?.catalog_checkbox?.w > 0) {
        console.log('PASS  catalog widget rects published');
      } else {
        console.log('FAIL  catalog_checkbox rect missing');
        failures++;
      }

      // Click the demo checkbox; widget state flips in the snapshot.
      if (await clickRect('catalog_checkbox')) {
        const deadline = Date.now() + POLL_TIMEOUT_MS;
        let ok = false;
        while (Date.now() < deadline) {
          const s2 = await state();
          if (s2?.catalog?.checked === true) { ok = true; break; }
          await sleep(300);
        }
        if (ok) console.log('PASS  catalog checkbox toggles via UI click');
        else { console.log('FAIL  checkbox state never flipped'); failures++; }
      } else {
        console.log('FAIL  catalog_checkbox rect never appeared');
        failures++;
      }

      // Click the counter button; clicks increments.
      if (await clickRect('catalog_button')) {
        const deadline = Date.now() + POLL_TIMEOUT_MS;
        let ok = false;
        while (Date.now() < deadline) {
          const s2 = await state();
          if (s2?.catalog?.clicks >= 1) { ok = true; break; }
          await sleep(300);
        }
        if (ok) console.log('PASS  catalog button click counted');
        else { console.log('FAIL  button clicks never incremented'); failures++; }
      } else {
        console.log('FAIL  catalog_button rect never appeared');
        failures++;
      }

      // Back to the label tool; label rects must be fresh again.
      if (await clickRect('nav_labels')) {
        const s = await waitView('labels');
        if (s !== null && s.rects?.label_7?.w > 0) {
          console.log('PASS  nav returns to labels view');
        } else {
          console.log('FAIL  labels view did not restore label rects');
          failures++;
        }
      } else {
        console.log('FAIL  nav_labels rect never appeared');
        failures++;
      }
    } else {
      console.log('FAIL  view never became components');
      failures++;
    }
  } else {
    console.log('FAIL  nav_components rect never appeared');
    failures++;
  }
}

// --- negative path ----------------------------------------------------------

{
  const errRes = await cmd('invoke definitely_not_registered');
  if (errRes?.startsWith('err ')) console.log('PASS  error path'); else { failures++; }
}

// --- post-input health + session cleanup -------------------------------------

{
  const post = await cmd('state');
  if (expectOk(post, 'state (post-input)')) console.log('PASS  state post-input');
}

{
  const res2 = await invoke('session_end');
  if (res2 !== null && res2.closed === true) {
    console.log('PASS  session_end closed the test project');
  }
}

console.log(failures === 0 ? '\nE2E PASS' : `\nE2E FAIL (${failures})`);
process.exit(failures === 0 ? 0 : 1);
