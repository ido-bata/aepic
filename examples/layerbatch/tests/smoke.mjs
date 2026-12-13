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
        const line = buf.toString('utf64').trim();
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

// --- fixture ---------------------------------------------------------------

{
  const res = await cmd('invoke session_begin', FIRST_TIMEOUT_MS);
  if (expectOk(res, 'session_begin')) console.log('PASS  session_begin');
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

// --- cleanup ----------------------------------------------------------------

await cmd('invoke session_end', FIRST_TIMEOUT_MS);

console.log(failures === 0 ? 'ALL PASS' : `${failures} FAILURE(S)`);
process.exit(failures === 0 ? 0 : 1);
