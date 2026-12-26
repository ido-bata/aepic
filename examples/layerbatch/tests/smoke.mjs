// E2E assertions for `aepic test --e2e` — LayerBatch independent plugin.
// Exercises: selected-layer bulk rename/opacity (route B + Undo group),
// keyframe ramp via typed TS bridge (route C), background duplicate.
// AE-side truth is observed through the ExtendScript DOM invokers
// (add_solid / layer_opacity / comp_layer_names), a different API
// surface than the AEGP calls under test.
//
// Usage: node tests/smoke.mjs
// Env:   AE_E2E_TRIGGER overrides the trigger path.

import { writeFileSync, existsSync, openSync, readSync, closeSync, fstatSync } from 'node:fs';
import { join } from 'node:path';

const trigger = process.env.AE_E2E_TRIGGER
  ?? join(process.env.TMPDIR ?? '/tmp', 'aepic-e2e-com.aepic.layerbatch.trigger');
const result = trigger + '.result';

const FIRST_TIMEOUT_MS = 90_000;
const CMD_TIMEOUT_MS = 15_000;
const POLL_TIMEOUT_MS = 20_000;

let offset = 0;
let failures = 0;

function sleep(ms) { return new Promise((r) => setTimeout(r, ms)); }

async function waitLine(timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (existsSync(result)) {
      const fd = openSync(result, 'r');
      const size = fstatSync(fd).size;
      if (size > offset) {
        const buf = Buffer.alloc(size - offset);
        readSync(fd, buf, 0, buf.length, offset);
        offset = size;
        const line = buf.toString('utf8').trim();
        if (line) { closeSync(fd); return line; }
      }
      closeSync(fd);
    }
    await sleep(200);
  }
  return null;
}

async function cmd(line, timeoutMs = CMD_TIMEOUT_MS) {
  writeFileSync(trigger, line + '\n');
  const res = await waitLine(timeoutMs);
  if (res === null) { console.log(`FAIL  ${line}  (timeout)`); failures++; return null; }
  console.log(`      ${line}  ->  ${res}`);
  return res;
}

function expectOk(res, label) {
  if (res === null) return false;
  if (!res.startsWith('ok ')) { console.log(`FAIL  ${label}: ${res}`); failures++; return false; }
  return true;
}

function payload(res) { return res.startsWith('ok ') ? res.slice(3) : null; }

async function invoke(name, args) {
  const line = args === undefined ? `invoke ${name}` : `invoke ${name} ${JSON.stringify(args)}`;
  const res = await cmd(line);
  if (!expectOk(res, `invoke ${name}`)) return null;
  try { return JSON.parse(payload(res)); }
  catch { console.log(`FAIL  ${name} payload not JSON`); failures++; return null; }
}

async function state() {
  const res = await cmd('state');
  if (!expectOk(res, 'state')) return null;
  try { return JSON.parse(payload(res)); }
  catch { console.log('FAIL  state payload is not JSON'); failures++; return null; }
}

function center(rect) {
  return { x: Math.round(rect.x + rect.w / 2), y: Math.round(rect.y + rect.h / 2) };
}

// Poll `state` until `pred(snapshot)` holds or the deadline passes.
async function pollState(pred, timeoutMs = POLL_TIMEOUT_MS) {
  const deadline = Date.now() + timeoutMs;
  let snap = null;
  while (Date.now() < deadline) {
    snap = await state();
    if (snap && pred(snap)) return snap;
    await sleep(300);
  }
  return snap;
}

// --- fixture ---------------------------------------------------------------

{
  const res = await cmd('invoke session_begin', FIRST_TIMEOUT_MS);
  if (!expectOk(res, 'session_begin') || JSON.parse(res.slice(3))?.session !== 'begun') {
    process.exit(1);
  }
  console.log('PASS  session_begin');
}
await invoke('new_project');
await invoke('new_comp', { name: 'Batch Comp', width: 320, height: 240, duration: 10 });
for (const n of ['Alpha', 'Beta', 'Gamma']) await invoke('add_solid', { name: n });
const names = await invoke('comp_layer_names');
const nameList = typeof names?.names === 'string' ? names.names.split(';') : (names?.names ?? []);
if (nameList.includes('Alpha') && nameList.includes('Gamma')) {
  console.log(`PASS  fixture layers -> ${JSON.stringify(nameList)}`);
} else {
  console.log(`FAIL  fixture layers: ${JSON.stringify(names)}`); failures++;
}

// --- route B: selected-layer bulk ops --------------------------------------

// Select two layers via the ExtendScript DOM (route C helper).
{
  const r = await invoke('select_layers', { names: ['Alpha', 'Beta'] });
  if (r && r.selected === 2) console.log('PASS  select_layers -> 2');
  else { console.log(`FAIL  select_layers: ${JSON.stringify(r)}`); failures++; }
}

// Rename selected: AE-side observation via comp_layer_names.
{
  const r = await invoke('rename_selected', { prefix: 'pre-' });
  if (!r || r.renamed !== 2) { console.log(`FAIL  rename_selected: ${JSON.stringify(r)}`); failures++; }
  const after = await invoke('comp_layer_names');
  const afterList = typeof after?.names === 'string' ? after.names.split(';') : (after?.names ?? []);
  const ok = afterList.includes('pre-Alpha') && afterList.includes('pre-Beta')
    && afterList.includes('Gamma') && !afterList.includes('Alpha') && !afterList.includes('Beta');
  if (ok) console.log('PASS  rename_selected observed via DOM');
  else { console.log(`FAIL  names after rename: ${JSON.stringify(afterList)}`); failures++; }
}

// Set opacity on selected: AE-side observation via layer_opacity.
{
  const r = await invoke('set_opacity', { percent: 50 });
  if (!r || r.set !== 2) { console.log(`FAIL  set_opacity: ${JSON.stringify(r)}`); failures++; }
  const a = await invoke('layer_opacity', { name: 'pre-Alpha' });
  const g = await invoke('layer_opacity', { name: 'Gamma' });
  if (a && Math.abs(a.opacity - 50) < 0.01 && g && Math.abs(g.opacity - 100) < 0.01) {
    console.log('PASS  set_opacity observed via DOM (selected=50, unselected=100)');
  } else {
    console.log(`FAIL  opacity: alpha=${JSON.stringify(a)} gamma=${JSON.stringify(g)}`); failures++;
  }
}

// --- route C: typed TS + keyframes ------------------------------------------

// ramp_times returns a typed number[] through the generated stub.
{
  const r = await invoke('ramp_times', { count: 4, step: 0.5 });
  if (r && Array.isArray(r.times) && r.times.length === 4
      && r.times[0] === 0 && r.times[3] === 1.5) {
    console.log(`PASS  ramp_times typed result -> ${JSON.stringify(r.times)}`);
  } else { console.log(`FAIL  ramp_times: ${JSON.stringify(r)}`); failures++; }
}

// Opacity ramp writes real keyframes on selected layers.
{
  const r = await invoke('add_opacity_ramp', { count: 2, end: 80, step: 0.5 });
  if (!r || r.keyframed < 1) { console.log(`FAIL  add_opacity_ramp: ${JSON.stringify(r)}`); failures++; }
  const kf = await invoke('layer_opacity_keyframes', { name: 'pre-Alpha' });
  if (kf && kf.keyframes >= 1) console.log(`PASS  keyframes on pre-Alpha -> ${kf.keyframes}`);
  else { console.log(`FAIL  keyframes: ${JSON.stringify(kf)}`); failures++; }
}

// Undo: one Cmd+Z via OS-level event must revert the whole ramp group.
{
  const before = await invoke('layer_opacity_keyframes', { name: 'pre-Alpha' });
  await cmd('key_os z cmd');
  await sleep(800);
  const after = await invoke('layer_opacity_keyframes', { name: 'pre-Alpha' });
  if (before && after && after.keyframes < before.keyframes) {
    console.log(`PASS  undo reverted keyframes (${before.keyframes} -> ${after.keyframes})`);
  } else {
    console.log(`FAIL  undo: before=${JSON.stringify(before)} after=${JSON.stringify(after)}`); failures++;
  }
}

// --- abnormal case: empty selection is a no-op, not an error --------------

{
  await invoke('deselect_all');
  const r = await invoke('rename_selected', { prefix: 'x-' });
  if (r && r.renamed === 0) console.log('PASS  empty selection -> renamed=0 (no error)');
  else { console.log(`FAIL  empty selection: ${JSON.stringify(r)}`); failures++; }
  // Re-select for the background test.
  await invoke('select_layers', { names: ['pre-Alpha', 'pre-Beta'] });
}

// --- background processing ---------------------------------------------------

{
  const namesBefore = await invoke('comp_layer_names');
  const before = typeof namesBefore?.names === 'string'
    ? namesBefore.names.split(';').filter(Boolean).length : 0;
  const start = await invoke('duplicate_selected', { copies: 2 });
  if (!start || start.started !== true) {
    console.log(`FAIL  duplicate_selected: ${JSON.stringify(start)}`); failures++;
  } else {
    // Poll duplicate_status until done (worker runs off the UI thread).
    const deadline = Date.now() + POLL_TIMEOUT_MS;
    let status = null;
    while (Date.now() < deadline) {
      status = await invoke('duplicate_status');
      if (status && status.state !== 'running' && status.state !== 'idle') break;
      await sleep(400);
    }
    const after = await invoke('comp_layer_names');
    const afterCount = typeof after?.names === 'string'
      ? after.names.split(';').filter(Boolean).length : 0;
    if (status?.state === 'done' && status.made === 4 && afterCount === before + 4) {
      console.log(`PASS  background duplicate -> made=${status.made}, layers ${before} -> ${afterCount}`);
    } else {
      console.log(`FAIL  background duplicate: status=${JSON.stringify(status)} layers ${before} -> ${afterCount}`);
      failures++;
    }
  }
}

// --- route A: real UI operations --------------------------------------------
// Drive the actual widgets: click the prefix input, type a prefix one key
// at a time, then click the buttons. Outcomes are observed through the
// published `status` text and independently through the ExtendScript DOM.

{
  // Duplicated layers may stay selected in AE; pin the selection to the
  // two named layers so UI-op counts are deterministic.
  await invoke('deselect_all');
  await invoke('select_layers', { names: ['pre-Alpha', 'pre-Beta'] });
  const snap = await pollState((s) => s.rects?.rename_button?.w > 0);
  const rects = snap?.rects ?? {};
  if (!rects.prefix_input || !rects.rename_button || !rects.opacity_button
      || !rects.ramp_button || !rects.dup_button) {
    console.log('FAIL  state never published widget rects'); failures++;
  } else {
    console.log(`PASS  state publishes widget rects -> ${JSON.stringify(Object.keys(rects))}`);

    // Focus the prefix input, clear it, and type `ui-` through the real
    // key path (one `key` command per character).
    const input = center(rects.prefix_input);
    await cmd(`click ${input.x} ${input.y}`);
    await cmd('key a cmd');
    await cmd('key backspace');
    let typedOk = true;
    for (const ch of 'ui-') {
      const res = await cmd(`key ${ch}`);
      if (res === null || !res.startsWith('ok')) typedOk = false;
    }
    const afterType = await pollState((s) => s.prefix === 'ui-');
    if (typedOk && afterType?.prefix === 'ui-') {
      console.log('PASS  typed prefix via UI key path -> "ui-"');
    } else {
      console.log(`FAIL  prefix after typing: ${JSON.stringify(afterType?.prefix)}`); failures++;
    }

    // Click "Rename Selected": CPUI action -> AEGP -> status text.
    // Selection is still pre-Alpha/pre-Beta from the earlier steps.
    const renameBtn = center(rects.rename_button);
    await cmd(`click ${renameBtn.x} ${renameBtn.y}`);
    const renamed = await pollState((s) => /Renamed \d+/.test(s.status ?? ''));
    const afterNames = await invoke('comp_layer_names');
    const nameList = typeof afterNames?.names === 'string' ? afterNames.names.split(';') : [];
    if (/Renamed 2/.test(renamed?.status ?? '')
        && nameList.includes('ui-pre-Alpha') && nameList.includes('ui-pre-Beta')) {
      console.log(`PASS  UI rename -> status "${renamed.status}", DOM shows ui-pre-*`);
    } else {
      console.log(`FAIL  UI rename: status=${JSON.stringify(renamed?.status)} names=${JSON.stringify(nameList)}`);
      failures++;
    }

    // Click "Opacity 50%" on the same selection.
    const opBtn = center(rects.opacity_button);
    await cmd(`click ${opBtn.x} ${opBtn.y}`);
    const opaqued = await pollState((s) => /Set opacity on \d+/.test(s.status ?? ''));
    const aOp = await invoke('layer_opacity', { name: 'ui-pre-Alpha' });
    if (/Set opacity on 2/.test(opaqued?.status ?? '') && aOp && Math.abs(aOp.opacity - 50) < 0.01) {
      console.log(`PASS  UI opacity -> status "${opaqued.status}", opacity=${aOp.opacity}`);
    } else {
      console.log(`FAIL  UI opacity: status=${JSON.stringify(opaqued?.status)} opacity=${JSON.stringify(aOp)}`);
      failures++;
    }

    // Click "Opacity Ramp": typed TS bridge path driven from the UI.
    const rampBtn = center(rects.ramp_button);
    await cmd(`click ${rampBtn.x} ${rampBtn.y}`);
    const ramped = await pollState((s) => /Keyframed \d+/.test(s.status ?? ''));
    const kf = await invoke('layer_opacity_keyframes', { name: 'ui-pre-Alpha' });
    if (/Keyframed [1-9]/.test(ramped?.status ?? '') && kf && kf.keyframes >= 1) {
      console.log(`PASS  UI ramp -> status "${ramped.status}", keyframes=${kf.keyframes}`);
    } else {
      console.log(`FAIL  UI ramp: status=${JSON.stringify(ramped?.status)} keyframes=${JSON.stringify(kf)}`);
      failures++;
    }

    // Click "Duplicate x3 (background)": exercises the worker path from
    // the real button; status transitions through "Duplicating…" to done.
    const dupBtn = center(rects.dup_button);
    await cmd(`click ${dupBtn.x} ${dupBtn.y}`);
    const duped = await pollState((s) => /Duplicated \d+/.test(s.status ?? ''), 30_000);
    if (/Duplicated [1-9]/.test(duped?.status ?? '')) {
      console.log(`PASS  UI background duplicate -> status "${duped.status}"`);
    } else {
      console.log(`FAIL  UI background duplicate: status=${JSON.stringify(duped?.status)}`);
      failures++;
    }
  }
}

// --- native selection: AEGP_SetSelection path ------------------------------
// `select_layers_native` drives Comp::set_selected_layers (route B);
// `selected_layer_names` observes the result through the ES DOM.

{
  await invoke('deselect_all');
  const r = await invoke('select_layers_native', { names: ['ui-pre-Alpha', 'Gamma'] });
  const sel = await invoke('selected_layer_names');
  const got = typeof sel?.names === 'string' ? sel.names.split(';').filter(Boolean).sort() : [];
  const want = ['Gamma', 'ui-pre-Alpha'];
  if (r?.selected === 2 && JSON.stringify(got) === JSON.stringify(want)) {
    console.log(`PASS  native AEGP selection -> selected=${r.selected}, DOM=${JSON.stringify(got)}`);
  } else {
    console.log(`FAIL  native selection: selected=${JSON.stringify(r)} names=${JSON.stringify(got)}`);
    failures++;
  }
  // Empty selection clears the timeline selection.
  const r2 = await invoke('select_layers_native', { names: [] });
  const sel2 = await invoke('selected_layer_names');
  if (r2?.selected === 0 && sel2?.names === '') {
    console.log('PASS  native selection clear -> 0 selected');
  } else {
    console.log(`FAIL  native selection clear: ${JSON.stringify(r2)} names=${JSON.stringify(sel2)}`);
    failures++;
  }
}

// --- stale handles: out-of-band ES deletes must fail cleanly --------------
// Holds Layer/Comp handles across ExtendScript deletes (invisible to AEGP)
// and asserts every subsequent safe-API call returns a clean error instead
// of dereferencing a stale pointer (design doc §4.2 proof).

{
  const r = await invoke('stale_layer_probe');
  const layerErr = typeof r?.layer_name_err === 'string' && r.layer_name_err.includes('no longer');
  const indexErr = typeof r?.layer_index_err === 'string' && r.layer_index_err.includes('no longer');
  const compOk = r?.comp_layers_after_layer_delete === 0;
  const compErr = typeof r?.comp_err_after_item_delete === 'string'
    && r.comp_err_after_item_delete.includes('no longer');
  if (layerErr && indexErr && compOk && compErr) {
    console.log('PASS  stale handles -> clean errors, comp survives layer delete');
  } else {
    console.log(`FAIL  stale_layer_probe: ${JSON.stringify(r)}`); failures++;
  }
}

// --- untitled project switch: held handles must not rebind (#50) -----------
// Item IDs restart per project (probe-verified), so without the untitled
// anchor a held Comp would silently resolve to the new project's
// colliding item. Sequence: mint+stash a Comp in project A, switch to
// untitled project B via AEGP_NewProject, then resolve the stashed
// handle — it must fail cleanly.

{
  const hold = await invoke('untitled_rebind_probe', { phase: 'hold' });
  const sw = await invoke('project_probe', { action: 'switch' });
  const use = await invoke('untitled_rebind_probe', { phase: 'use' });
  const err = typeof use?.use?.err === 'string' ? use.use.err : '';
  if (hold?.held === true
      && err.includes('replaced by a different project')) {
    console.log(`PASS  untitled switch -> held comp fails cleanly ("${err}")`);
  } else {
    console.log(`FAIL  untitled rebind: hold=${JSON.stringify(hold)} use=${JSON.stringify(use)}`);
    failures++;
  }
  // Diagnostic dump for the identity evaluation evidence.
  console.log('PROBE switch ->', JSON.stringify(sw?.probe ?? sw));
}

// --- cleanup ----------------------------------------------------------------

await cmd('invoke session_end', FIRST_TIMEOUT_MS);

console.log(failures === 0 ? 'ALL PASS' : `${failures} FAILURE(S)`);
process.exit(failures === 0 ? 0 : 1);
