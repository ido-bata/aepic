// E2E assertions for `aepic test --e2e` — drives the plugin's file
// protocol and checks *falsifiable* results on real After Effects.
//
// Assertion routes (per the release-readiness contract):
//   A — UI input state changes: real `click`/`key_text` injection at the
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
// below menu key equivalents. `key_text` never forwards and requires
// text focus. `key_os` posts a CGEvent into AE's own
// event stream (`NSApp.sendEvent`), the level where Cmd+Z resolves to
// AE's Undo command — use it for shortcut assertions.
//
// Run via `aepic test --e2e`, which verifies the build and provides
// the per-plugin trigger path.

import { writeFileSync, openSync, readSync, closeSync, lstatSync, fstatSync, constants } from 'node:fs';

const smokeStarted = performance.now();
const trigger = process.env.AE_E2E_TRIGGER;
if (!trigger) throw new Error('Missing AE_E2E_TRIGGER; run aepic test --e2e');
const result = trigger + '.result';
const deadline = process.env.AE_E2E_DEADLINE_NS;

const FIRST_TIMEOUT_MS = 90_000; // AE launch + plugin load + panel open
const CMD_TIMEOUT_MS = 15_000;
const POLL_TIMEOUT_MS = 10_000;

let offset = 0;
let failures = 0;
let responseFd;
process.on('exit', () => {
  if (responseFd !== undefined) closeSync(responseFd);
});

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function waitLine(timeoutMs) {
  const deadline = performance.now() + timeoutMs;
  let observedSize = offset;
  while (performance.now() < deadline) {
    const size = responseSize(observedSize) ?? 0;
    observedSize = size;
    if (size > offset) {
      let buf, bytes;
      try {
        buf = Buffer.alloc(size - offset);
        bytes = readSync(responseFd, buf, 0, buf.length, offset);
      } catch (e) {
        channelFailure(`cannot read response: ${e.code}`);
      }
      if (bytes !== buf.length) channelFailure('short response read');
      const end = buf.indexOf(10);
      if (end >= 0) {
        if (end + 1 !== buf.length) channelFailure('expected exactly one complete response line');
        if (responseSize() !== size) channelFailure('response changed during read');
        if (channelStat(trigger) !== undefined) channelFailure('response before request was consumed');
        offset = size;
        return buf.toString('utf8', 0, end).trim();
      }
    }
    await sleep(200);
  }
  return null;
}

function channelFailure(reason) {
  console.log(`FAIL  response channel: ${reason}`);
  process.exit(1);
}

function channelStat(path) {
  try {
    return lstatSync(path, { throwIfNoEntry: false, bigint: true });
  } catch (e) {
    channelFailure(`cannot inspect channel: ${e.code}`);
  }
}

function responseSize(minimum = offset) {
  const entry = channelStat(result);
  if (!entry) {
    if (responseFd !== undefined) channelFailure('response disappeared');
    return undefined;
  }
  if (!entry.isFile()) channelFailure('response is not a regular file');
  if (entry.size < BigInt(minimum)) channelFailure('response shrank');
  if ((responseFd === undefined || entry.size > BigInt(offset)) && channelStat(trigger) !== undefined) {
    channelFailure('response before request was consumed');
  }
  let pinned;
  try {
    responseFd ??= openSync(result, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
    pinned = fstatSync(responseFd, { bigint: true });
  } catch (e) {
    channelFailure(`cannot inspect response: ${e.code}`);
  }
  if (!pinned.isFile() || pinned.dev !== entry.dev || pinned.ino !== entry.ino) channelFailure('response file changed');
  if (pinned.size < entry.size) channelFailure('response shrank during inspection');
  if (pinned.size > BigInt(Number.MAX_SAFE_INTEGER)) channelFailure('response too large');
  if (pinned.size > entry.size && pinned.size > BigInt(offset) && channelStat(trigger) !== undefined) {
    channelFailure('response before request was consumed');
  }
  return Number(pinned.size);
}

function send(line) {
  const prior = responseSize();
  if (offset === 0 ? prior !== undefined : prior !== offset) channelFailure('unexpected response before request');
  if (deadline !== undefined) {
    const uv = /^1\.(\d+)\.\d+$/.exec(process.versions?.uv ?? '');
    if (process.platform !== 'darwin' || !uv || Number(uv[1]) < 48) {
      channelFailure('E2E deadline requires macOS and Node with libuv 1.48 or later in major version 1');
    }
    if (!/^[1-9][0-9]*$/.test(deadline) || process.hrtime.bigint() >= BigInt(deadline)) {
      channelFailure('E2E work deadline expired or invalid');
    }
  }
  try {
    writeFileSync(trigger, line + '\n', { flag: 'wx' });
  } catch (e) {
    channelFailure(`cannot publish request: ${e.code}`);
  }
}

async function cmd(line, timeoutMs = CMD_TIMEOUT_MS) {
  if (failures > 0 && line !== 'state' && line !== 'invoke session_end' && line !== 'invoke ae_counts') return null;
  send(line);
  const res = await waitLine(timeoutMs);
  if (res === null) {
    console.log(`FAIL  ${line}  (timeout)`);
    // Replies have no request ID. A late reply must never authorize
    // the next command, especially a mutation or session cleanup.
    process.exit(1);
  }
  console.log(`      ${line}  ->  ${res}`);
  return res;
}

function isOk(res) {
  return res === 'ok' || res?.startsWith('ok ');
}

function expectOk(res, label) {
  if (res === null) return false;
  if (!isOk(res)) {
    console.log(`FAIL  ${label}: expected ok, got ${res}`);
    failures++;
    return false;
  }
  return true;
}

function payload(res) {
  return res?.startsWith('ok ') ? res.slice(3) : null;
}

// Diagnostic variant of `cmd`: replies have no request ID, so a
// timed-out command leaves a late reply that would be misattributed
// to the next command — the run still cannot continue and exits.
// An `err` reply, however, is reported without counting as a
// failure: dumpContext must not inflate the failure count.
async function diagCmd(line) {
  send(line);
  const res = await waitLine(CMD_TIMEOUT_MS);
  if (res === null) {
    console.log(`FAIL  ${line}  (timeout)`);
    process.exit(1);
  }
  return res;
}

async function diagState() {
  const res = await diagCmd('state');
  try {
    return JSON.parse(payload(res) ?? 'null');
  } catch {
    return null;
  }
}

// Cross-API correlation snapshot for failure triage: the
// ExtendScript DOM's project/active item vs the AEGP project/comp
// signals the panel tracks, plus the panel fields a failure is
// about.
async function dumpContext(label) {
  const res = await diagCmd('invoke comp_context');
  const s = await diagState();
  console.log(
    `      context(${label}): ${res} | ` +
      `state comp=${s?.comp} layer_name=${JSON.stringify(s?.layer_name)} ` +
      `view=${s?.view} active_item=${s?.active_item} name_input_focused=${s?.name_input_focused} ` +
      `catalog_checked=${s?.catalog?.checked} catalog_clicks=${s?.catalog?.clicks} ` +
      `name_input=${JSON.stringify(s?.rects?.name_input)} ` +
      `create_button=${JSON.stringify(s?.rects?.create_button)} ` +
      `checkbox=${JSON.stringify(s?.rects?.catalog_checkbox)} ` +
      `button=${JSON.stringify(s?.rects?.catalog_button)} ` +
      `reset=${JSON.stringify(s?.rects?.catalog_reset)}`
  );
}

async function state() {
  const res = await cmd('state');
  if (res === null) {
    console.log('FAIL  state reply missing');
    failures++;
    return null;
  }
  if (!expectOk(res, 'state')) return null;
  try {
    const parsed = JSON.parse(payload(res));
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed) &&
        (parsed.view === 'labels' || parsed.view === 'components')) return parsed;
  } catch {
    // The payload must be a JSON object.
  }
  console.log(`FAIL  invalid state payload: ${payload(res)}`);
  failures++;
  return null;
}

async function invoke(name, args, timeoutMs = CMD_TIMEOUT_MS) {
  const line = args === undefined ? `invoke ${name}` : `invoke ${name} ${JSON.stringify(args)}`;
  const res = await cmd(line, timeoutMs);
  if (!expectOk(res, `invoke ${name}`)) return null;
  try {
    return JSON.parse(payload(res));
  } catch {
    console.log(`FAIL  ${name} payload is not JSON: ${payload(res)}`);
    failures++;
    return null;
  }
}

function validRect(r) {
  if (![r?.x, r?.y, r?.w, r?.h].every(Number.isFinite) || r.w <= 0 || r.h <= 0) return false;
  const { x, y } = center(r);
  const right = r.x + r.w;
  const bottom = r.y + r.h;
  return [x, y, right, bottom].every(Number.isFinite) &&
    r.x <= x && x < right && r.y <= y && y < bottom;
}

function center(rect) {
  return { x: Math.round(rect.x + rect.w / 2), y: Math.round(rect.y + rect.h / 2) };
}

// Only the known prior value may be a stale observation.
async function observeTransition(name, before, expected) {
  if (failures > 0) return null;
  const field = name === 'comp_layer_count' ? 'layers' : 'labels';
  const deadline = performance.now() + POLL_TIMEOUT_MS;
  while (performance.now() < deadline) {
    const last = await invoke(name);
    if (last?.[field] === expected) return last;
    if (last?.[field] !== before) {
      if (failures === 0) {
        console.log(`FAIL  ${name} unexpected transition: ${JSON.stringify(last)}`);
        failures++;
      }
      return null;
    }
    await sleep(400);
  }
  console.log(`FAIL  ${name} stayed at ${before}, expected ${expected}`);
  failures++;
  return null;
}

// --- session safety --------------------------------------------------------

// session_begin: refuses to touch a project that already has content.
{
  const started = await invoke('session_begin', undefined, FIRST_TIMEOUT_MS);
  if (started?.session !== 'begun') {
    if (failures === 0) console.log(`FAIL  session_begin payload: ${JSON.stringify(started)}`);
    process.exit(1);
  }
  console.log('PASS  session_begin (safe fixture)');
}

// Baseline AE-side observation before any test mutation.
const baseCounts = await invoke('ae_counts');
if (baseCounts?.items !== 0 || baseCounts.comps !== 0) {
  console.log(`FAIL  AE project baseline is not proven empty; aborting (${JSON.stringify(baseCounts)})`);
  await dumpContext('unsafe_baseline');
  console.log('SKIP  session_end: refusing to close an unverified project');
  process.exit(1);
}
console.log(`PASS  ae_counts baseline -> ${JSON.stringify(baseCounts)}`);

// --- route C: typed TS result + real AE state ------------------------------

let fixtureReady = false;

// new_comp: typed stub result, then independent DOM observation.
{
  const res = await invoke('new_comp', { name: 'E2E Comp', width: 320, height: 240, duration: 10 });
  if (res?.created_comp === true) console.log('PASS  new_comp typed result');
  else if (res !== null || failures === 0) {
    console.log(`FAIL  new_comp payload: ${JSON.stringify(res)}`);
    failures++;
  }
  const counts = await invoke('ae_counts');
  if (
    counts !== null &&
    counts.items === baseCounts.items + 1 &&
    counts.comps === baseCounts.comps + 1
  ) {
    fixtureReady = res?.created_comp === true;
    if (fixtureReady) console.log(`e2e: fixture ready (${(performance.now() - smokeStarted).toFixed(1)}ms after smoke start)`);
    console.log(`PASS  ae_counts observed new comp -> ${JSON.stringify(counts)}`);
  } else {
    console.log(`FAIL  ae_counts after new_comp: ${JSON.stringify(counts)} (expected items=${baseCounts.items + 1}, comps=${baseCounts.comps + 1})`);
    failures++;
  }
}

// --- route A: UI input state changes ----------------------------------------

const layerName = 'e2e-null';

function activeLabelView(s) {
  return s?.comp === 'E2E Comp' && s.active_item === true && s.view === 'labels';
}

function nameInputReady(s) {
  return activeLabelView(s) && validRect(s.rects?.name_input);
}

function focusedNameInput(s) {
  return nameInputReady(s) && s.name_input_focused === true;
}

function requireNameInputFocus(s, step) {
  if (s === null) return false;
  if (focusedNameInput(s)) return true;
  console.log(`FAIL  ${step}: name input focus not verified (comp=${s?.comp}, view=${s?.view}, focused=${s?.name_input_focused})`);
  failures++;
  return false;
}

async function prepareNameInput(rect) {
  const { x, y } = center(rect);
  console.log(`      name_input: view=labels rect=${JSON.stringify(rect)} center=(${x}, ${y})`);
  if (!expectOk(await cmd(`click ${x} ${y}`), 'name input click')) return false;
  let beforeClear;
  for (const line of ['key_text a cmd', 'key_text backspace']) {
    const current = await state();
    if (!requireNameInputFocus(current, `before ${line}`)) return false;
    if (typeof current.layer_name !== 'string' || (beforeClear !== undefined && beforeClear !== current.layer_name)) {
      console.log(`FAIL  unexpected name before ${line}: ${JSON.stringify(current.layer_name)}`);
      failures++;
      return false;
    }
    beforeClear = current.layer_name;
    if (!expectOk(await cmd(line), line)) return false;
  }
  const deadline = performance.now() + POLL_TIMEOUT_MS;
  while (performance.now() < deadline) {
    const current = await state();
    if (!requireNameInputFocus(current, 'after name clear')) return false;
    if (current.layer_name === '') return true;
    if (current.layer_name !== beforeClear) {
      console.log(`FAIL  unexpected name after clear: ${JSON.stringify(current.layer_name)}`);
      failures++;
      return false;
    }
    await sleep(150);
  }
  console.log('FAIL  could not verify cleared layer name');
  failures++;
  return false;
}

// Unproven input suppresses the remaining test actions; only
// diagnostics, post-input health, and session cleanup still run.
let aeInputOk = false;

// Wait for published widget rects (empty on the first rendered frame).
let snap = null;
if (fixtureReady && failures === 0) {
  const deadline = performance.now() + CMD_TIMEOUT_MS;
  while (performance.now() < deadline) {
    snap = await state();
    if (snap === null) break;
    // A new comp can precede the panel's first poll. No input is allowed yet.
    if (snap.view === 'labels' && snap.comp === null && snap.active_item === false &&
        (snap.target === 'pending' || snap.target === 'none')) {
      await sleep(150);
      continue;
    }
    if (!activeLabelView(snap)) {
      console.log(`FAIL  unexpected name input target (comp=${snap.comp}, view=${snap.view}, active_item=${snap.active_item})`);
      failures++;
      break;
    }
    if (nameInputReady(snap)) break;
    if (snap.rects && Object.hasOwn(snap.rects, 'name_input')) {
      console.log(`FAIL  invalid name_input rect: ${JSON.stringify(snap.rects.name_input)}`);
      failures++;
      break;
    }
    await sleep(300);
  }
}
if (fixtureReady && failures === 0 && !nameInputReady(snap)) {
  console.log('FAIL  state never published widget rects');
  failures++;
} else if (fixtureReady && failures === 0) {
  console.log(`PASS  state publishes widget rects -> ${JSON.stringify(snap.rects)}`);

  let typed = await prepareNameInput(snap.rects.name_input);
  // Ack ≠ applied: after every `key_text` command, poll `state` until
  // layer_name shows the expected prefix. The first divergence is
  // reported with its index — a dropped char, a focus loss, or a
  // stale snapshot stay distinguishable instead of collapsing into
  // one opaque FAIL.
  for (let i = 0; typed && i < layerName.length; i++) {
    const ch = layerName[i];
    const res = await cmd(`key_text ${ch}`);
    if (!isOk(res)) {
      console.log(`FAIL  key_text '${ch}' (index ${i}): ${res}`);
      failures++;
      typed = false;
      break;
    }
    const expected = layerName.slice(0, i + 1);
    const deadline = performance.now() + POLL_TIMEOUT_MS;
    let applied = false;
    let last = null;
    while (performance.now() < deadline) {
      last = await state();
      if (!requireNameInputFocus(last, `after key_text '${ch}' (index ${i})`)) {
        typed = false;
        break;
      }
      if (last.layer_name === expected) {
        applied = true;
        break;
      }
      if (last.layer_name !== layerName.slice(0, i)) {
        console.log(`FAIL  unexpected name at index ${i}: ${JSON.stringify(last.layer_name)}; expected ${JSON.stringify(expected)}`);
        failures++;
        typed = false;
        break;
      }
      await sleep(150);
    }
    if (!typed) break;
    if (!applied) {
      console.log(
        `FAIL  key_text '${ch}' (index ${i}): layer_name never became "${expected}" ` +
          `(last: ${JSON.stringify(last?.layer_name)})`
      );
      failures++;
      typed = false;
      break;
    }
  }
  if (typed) {
    const after = await state();
    if (requireNameInputFocus(after, 'after typing')) {
      aeInputOk = after.layer_name === layerName;
      if (aeInputOk) {
        console.log(`PASS  typed layer name via key_text -> "${after.layer_name}"`);
      } else {
        console.log(`FAIL  layer_name after typing: ${JSON.stringify(after.layer_name)} (expected "${layerName}")`);
        failures++;
      }
    }
  }
}

// --- route B: AEGP op + independent AE-side observation --------------------

async function runLayerCases() {
  // ExtendScript confirms the layer independently of the AEGP API.
  const rect = snap.rects.create_button;
  const btn = center(rect);
  console.log(`      create_button: view=${snap.view} rect=${JSON.stringify(rect)} center=(${btn.x}, ${btn.y})`);
  if (!expectOk(await cmd(`click ${btn.x} ${btn.y}`), 'create click')) {
    await dumpContext('create_click');
    return;
  }
  const created = await observeTransition('comp_layer_count', 0, 1);
  if (created === null) {
    await dumpContext('create_observation');
    return;
  }
  const names = await invoke('comp_layer_names');
  if (typeof names?.names !== 'string' || !names.names.split(';').includes(layerName)) {
    console.log(`FAIL  layer names after create: ${JSON.stringify(names)}`);
    failures++;
    await dumpContext('layer_names');
    return;
  }
  console.log(`PASS  create_null via UI click -> layer observed in AE (${names.names})`);

  // Same operation through the named-invoker route.
  {
    const res = await invoke('create_null', { name: 'E2E Invoker' });
    if (res?.created !== 'E2E Invoker') {
      console.log(`FAIL  create_null did not confirm creation: ${JSON.stringify(res)}`);
      failures++;
      await dumpContext('create_null');
      return;
    }
    console.log('PASS  create_null invoker typed result');
    const layers = await observeTransition('comp_layer_count', 1, 2);
    if (layers === null) {
      await dumpContext('invoker_create_observation');
      return;
    }
    console.log('PASS  invoker-created layer observed in AE');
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
      info.layerCount === layersBefore.layers + 2
    ) {
      console.log(`PASS  comp_info nested object (${info.name} ${info.width}x${info.height}, ${info.layerCount} layers)`);
    } else {
      console.log(`FAIL  comp_info payload: ${JSON.stringify(info)}`);
      failures++;
      await dumpContext('comp_info');
      return;
    }
    const byName = await invoke('layers_by_name', { names: ['e2e-null', 'E2E Invoker'] });
    // Results come back in comp stack order (top layer first): 'E2E
    // Invoker' was created after 'e2e-null', so it sits above it.
    if (byName !== null && byName.names === 'E2E Invoker;e2e-null') {
      console.log('PASS  layers_by_name array param');
    } else {
      console.log(`FAIL  layers_by_name payload: ${JSON.stringify(byName)}`);
      failures++;
      await dumpContext('layers_by_name');
      return;
    }
  }

  // --- shortcut: real undo through OS-level delivery --------------------------

  // `key z cmd` (PanelBackend level) stops at the responder chain and
  // cannot reach menu key equivalents; `key_os` posts a CGEvent into
  // AE's event stream where Cmd+Z resolves to the real Undo command.
  // Verified by independent DOM observation of the layer count.
  {
    let s = await state();
    if (activeLabelView(s) && s.name_input_focused === true) {
      if (!expectOk(await cmd('key_text tab'), 'key_text tab')) {
        await dumpContext('undo_tab');
        return;
      }
      s = await state();
    }
    if (!activeLabelView(s) || s.name_input_focused !== false) {
      console.log(`FAIL  cannot verify text focus left before Undo (focused=${s?.name_input_focused})`);
      failures++;
      await dumpContext('undo_focus');
      return;
    }
    if (!expectOk(await cmd('key_os z cmd'), 'key_os z cmd')) {
      await dumpContext('undo_key');
      return;
    }
    const undone = await observeTransition('comp_layer_count', 2, 1);
    if (undone === null) {
      await dumpContext('undo_count');
      return;
    }
    console.log('PASS  cmd+z undid the AEGP layer creation (real AE undo)');
  }

  // --- layer labels: UI apply + independent AE-side readback ------------------
  //
  // The previous Undo left 'e2e-null'. Add two layers below for the batch test.

  // Negative paths first: invalid slot and empty selection must fail
  // before any AE mutation.
  {
    for (const label of [-256, -1, 17, 99, 263, 1.5]) {
      const bad = await cmd(`invoke apply_label ${JSON.stringify({ label })}`);
      if (bad?.startsWith('err ') && bad.includes('invalid label slot')) {
        console.log(`PASS  rejected invalid slot ${label}`);
      } else {
        console.log(`FAIL  invalid slot ${label}: ${bad}`);
        failures++;
        return;
      }
    }

    const cleared = await invoke('select_layers', { names: [] });
    if (cleared?.selected !== 0) {
      console.log(`FAIL  could not clear selection: ${JSON.stringify(cleared)}`);
      failures++;
      return;
    }
    const none = await cmd('invoke apply_label {"label":3}');
    if (none?.startsWith('err ') && none.includes('no layers selected')) console.log('PASS  apply_label rejects empty selection');
    else {
      console.log(`FAIL  apply_label empty selection: ${none}`);
      failures++;
      return;
    }
  }

  // Use distinct initial labels so partial undo cannot pass. The third
  // layer is an unselected control, observed through the ExtendScript DOM.
  async function checkLabelBatch() {
    for (const name of ['Second', 'Control']) {
      if ((await invoke('create_null', { name }))?.created !== name) {
        throw new Error(`cannot create ${name}`);
      }
    }
    for (const [name, label] of [['e2e-null', 2], ['Second', 4], ['Control', 6]]) {
      const selected = await invoke('select_layers', { names: [name] });
      if (selected?.selected !== 1) throw new Error(`cannot select ${name}`);
      const result = await invoke('apply_label', { label });
      if (result?.applied !== 1 || result.skipped_locked !== 0) throw new Error(`cannot initialize ${name}`);
    }
    const before = 'Control=6;Second=4;e2e-null=2';
    if ((await invoke('layer_labels'))?.labels !== before) throw new Error('wrong label fixture');
    const names = ['Second', 'e2e-null'];
    if ((await invoke('select_layers', { names }))?.selected !== 2) throw new Error('wrong selection');

    function matchesSelection(s, expected) {
      return activeLabelView(s) && s.name_input_focused === false && s.selection === 'ready' &&
        Array.isArray(s.layers) && s.layers.length === names.length &&
        names.every((name, i) => s.layers.some(l =>
          l?.name === name && l.label === expected[i] && l.locked === false
        ));
    }

    async function waitSelection(expected) {
      const deadline = performance.now() + POLL_TIMEOUT_MS;
      while (performance.now() < deadline) {
        const s = await state();
        if (!activeLabelView(s)) throw new Error('active label target no longer verified');
        if (s.name_input_focused !== false) throw new Error('name input focus is not clear');
        if (matchesSelection(s, expected)) return;
        await sleep(300);
      }
      throw new Error(`panel did not reflect selection labels ${expected}`);
    }

    await waitSelection([4, 2]);
    for (const slot of [7, 0]) {
      const s = await state();
      if (!matchesSelection(s, [4, 2])) throw new Error(`selection changed before clicking slot ${slot}`);
      const chip = s.rects?.[`label_${slot}`];
      if (!validRect(chip)) throw new Error(`missing or invalid chip rect ${slot}`);
      const { x, y } = center(chip);
      console.log(`      label_${slot}: rect=${JSON.stringify(chip)} center=(${x}, ${y})`);
      if (!expectOk(await cmd(`click ${x} ${y}`), 'label click')) throw new Error(`slot ${slot} click failed`);
      const expected = `Control=6;Second=${slot};e2e-null=${slot}`;
      if (!await observeTransition('layer_labels', before, expected)) throw new Error(`slot ${slot} did not apply`);
      await waitSelection([slot, slot]);
      if (!expectOk(await cmd('key_os z cmd'), 'Undo')) throw new Error(`slot ${slot} Undo failed`);
      if (!await observeTransition('layer_labels', expected, before)) throw new Error(`slot ${slot} did not revert`);
      await waitSelection([4, 2]);
      console.log(`PASS  slot ${slot}: both labels changed and reverted in one Undo; control unchanged`);
    }
  }

  try {
    await checkLabelBatch();
  } catch (error) {
    console.log(`FAIL  label batch: ${error.message}`);
    if (failures === 0) failures++;
    await dumpContext('label_batch');
    return;
  }

  // --- label request counts across editable / mixed / locked selections -----
  //
  // The apply path must touch only editable selected layers: the report's
  // applied/skipped_locked counts are the request count, and layer_labels
  // is the independent readback proving locked and unselected layers kept
  // their labels.
  async function checkLabelCounts() {
    const mixedNames = ['Second', 'e2e-null'];
    async function select(names) {
      const result = await invoke('select_layers', { names });
      if (result?.selected !== names.length) {
        throw new Error(`selection ${JSON.stringify(names)} not confirmed: ${JSON.stringify(result)}`);
      }
    }
    async function lock(name, locked) {
      const result = await invoke('set_layer_locked', { name, locked });
      if (result?.name !== name || result.locked !== locked) {
        throw new Error(`locked=${locked} for ${name} not confirmed: ${JSON.stringify(result)}`);
      }
    }
    async function apply(label, applied, skipped) {
      const result = await invoke('apply_label', { label });
      if (result?.applied !== applied || result.skipped_locked !== skipped) {
        throw new Error(`label ${label}: expected applied=${applied} skipped_locked=${skipped}, got ${JSON.stringify(result)}`);
      }
    }
    async function expectLabels(expected) {
      const result = await invoke('layer_labels');
      if (result?.labels !== expected) {
        throw new Error(`expected labels "${expected}", got ${JSON.stringify(result)}`);
      }
    }

    await select(['Control']);
    await apply(8, 1, 0);
    await expectLabels('Control=8;Second=4;e2e-null=2');
    console.log('PASS  editable selection: applied=1 skipped_locked=0');
    await apply(6, 1, 0);
    await expectLabels('Control=6;Second=4;e2e-null=2');

    await lock('Second', true);
    await select(mixedNames);
    await apply(9, 1, 1);
    await expectLabels('Control=6;Second=4;e2e-null=9');
    console.log('PASS  mixed selection: applied=1 skipped_locked=1; locked layer kept its label');

    await lock('e2e-null', true);
    await apply(10, 0, 2);
    await expectLabels('Control=6;Second=4;e2e-null=9');
    console.log('PASS  all-locked selection: applied=0 skipped_locked=2; no label changed');

    for (const [name, label] of [['Second', 4], ['e2e-null', 2]]) {
      await lock(name, false);
      await select([name]);
      await apply(label, 1, 0);
    }
    await expectLabels('Control=6;Second=4;e2e-null=2');
    await select([]);
  }

  try {
    await checkLabelCounts();
  } catch (error) {
    console.log(`FAIL  label counts: ${error.message}`);
    if (failures === 0) failures++;
    await dumpContext('label_counts');
    return;
  }
}

const layersBefore = aeInputOk ? await invoke('comp_layer_count') : null;
if (aeInputOk) snap = await state();
if (aeInputOk && (
  !focusedNameInput(snap) ||
  snap.layer_name !== layerName ||
  !validRect(snap.rects?.create_button) ||
  layersBefore?.layers !== 0
)) {
  console.log('FAIL  create target or input changed before click');
  failures++;
  aeInputOk = false;
}
if (!aeInputOk) {
  console.log('SKIP  route B + label sections: input or target verification failed — dependent AE writes suppressed');
  await dumpContext('input_failure');
} else {
  await runLayerCases();
}

// --- components catalog ----------------------------------------------------
//
// The catalog is a second top-level view behind the segmented nav. We
// drive it entirely through published widget rects: switch views, then
// click a checkbox and a button and read the widget state back from the
// `state` snapshot. No AE objects are touched by this section.

if (aeInputOk && failures === 0) {
  async function catalogFailure(key, detail) {
    console.log(`FAIL  ${key}: ${detail}`);
    failures++;
    await dumpContext(key);
  }

  async function waitView(from, name, rectKey) {
    const deadline = performance.now() + POLL_TIMEOUT_MS;
    while (performance.now() < deadline) {
      const s = await state();
      if (s === null) {
        await dumpContext(name);
        return false;
      }
      if (s.view === name && (!rectKey || validRect(s.rects?.[rectKey]))) return true;
      if (s.view !== from && s.view !== name) {
        await catalogFailure(name, `unexpected view after navigation: ${s.view}`);
        return false;
      }
      await sleep(150);
    }
    await catalogFailure(name, rectKey ? `view or ${rectKey} rect not verified` : 'view not verified');
    return false;
  }

  async function clickNav(key, from) {
    const deadline = performance.now() + POLL_TIMEOUT_MS;
    while (performance.now() < deadline) {
      const s = await state();
      if (s === null) {
        await dumpContext(key);
        return false;
      }
      if (s.view !== from) {
        await catalogFailure(key, `expected ${from} view, got ${s.view}`);
        return false;
      }
      const r = s?.rects?.[key];
      if (validRect(r)) {
        const c = center(r);
        console.log(`      ${key}: view=${s.view} rect=${JSON.stringify(r)} center=(${c.x}, ${c.y})`);
        if (expectOk(await cmd(`click ${c.x} ${c.y}`), key)) return true;
        await dumpContext(key);
        return false;
      }
      await sleep(150);
    }
    await catalogFailure(key, 'valid navigation rect never appeared');
    return false;
  }

  async function changeWidget(key, field, expectedAfter) {
    const s = await state();
    if (s === null) {
      await dumpContext(key);
      return;
    }
    const rect = s?.rects?.[key];
    const before = s?.catalog?.[field];
    const validValue = field === 'checked'
      ? (value) => typeof value === 'boolean'
      : (value) => Number.isSafeInteger(value) && value >= 0;
    if (s?.view !== 'components' || !validRect(rect) || !validValue(before)) {
      await catalogFailure(key, `invalid baseline: view=${s?.view} rect=${JSON.stringify(rect)} ${field}=${JSON.stringify(before)}`);
      return;
    }
    const expected = expectedAfter(before);
    if (!validValue(expected)) {
      await catalogFailure(key, `cannot transition from ${field}=${JSON.stringify(before)}`);
      return;
    }
    const { x, y } = center(rect);
    console.log(`      ${key}: view=${s.view} rect=${JSON.stringify(rect)} center=(${x}, ${y}) ${field} before=${before} expected=${expected}`);
    if (!expectOk(await cmd(`click ${x} ${y}`), key)) {
      await dumpContext(key);
      return;
    }
    const deadline = performance.now() + POLL_TIMEOUT_MS;
    while (performance.now() < deadline) {
      const after = await state();
      if (after === null) {
        await dumpContext(key);
        return;
      }
      const observed = after?.catalog?.[field];
      const afterRect = JSON.stringify(after?.rects?.[key]);
      if (after?.view !== 'components' || (observed !== before && observed !== expected)) {
        await catalogFailure(key, `unexpected state: view=${after?.view} rect=${afterRect} ${field} before=${before} after=${JSON.stringify(observed)} expected=${expected}`);
        return;
      }
      if (observed === expected) {
        console.log(`PASS  ${key}: observed ${field} ${before} -> ${observed} (view=${after.view}, rect=${afterRect})`);
        return observed;
      }
      await sleep(150);
    }
    await catalogFailure(key, `${field} stayed at ${before}; expected ${expected}`);
  }

  async function runCatalogCases() {
    if (!await clickNav('nav_components', 'labels') || !await waitView('labels', 'components')) return;
    console.log('PASS  nav switches to components catalog');
    if (await changeWidget('catalog_checkbox', 'checked', (v) => !v) === undefined) return;
    const incremented = await changeWidget('catalog_button', 'clicks', (v) => v + 1);
    if (incremented === undefined) return;
    if (await changeWidget('catalog_reset', 'clicks', (v) => v === incremented ? 0 : undefined) === undefined) return;
    if (await clickNav('nav_labels', 'components') && await waitView('components', 'labels', 'label_7')) {
      console.log('PASS  nav returns to labels view');
    }
  }

  await runCatalogCases();
}

// --- negative path ----------------------------------------------------------

if (aeInputOk && failures === 0) {
  const errRes = await cmd('invoke definitely_not_registered');
  if (errRes?.startsWith('err ')) console.log('PASS  error path'); else { failures++; }
}

// --- post-input health + session cleanup -------------------------------------

{
  if (await state() !== null) console.log('PASS  state post-input');
}

{
  const res2 = await invoke('session_end');
  if (res2 !== null && res2.closed === true) {
    console.log('PASS  session_end closed the test project');
  } else {
    console.log('FAIL  session_end did not confirm closure');
    failures++;
  }
}

console.log(failures === 0 ? '\nE2E PASS' : `\nE2E FAIL (${failures})`);
process.exit(failures === 0 ? 0 : 1);
