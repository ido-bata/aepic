// E2E assertions for `aepic test --e2e` — drives the plugin's file
// protocol (click/key/state/invoke) and checks structured results.
//
// Usage: node tests/smoke.mjs [project-dir]
// Env:   AE_E2E_TRIGGER overrides the trigger path (must match the
//        plugin's; default $TMPDIR/aepic-e2e.trigger).

import { writeFileSync, existsSync, openSync, readSync, closeSync, fstatSync } from 'node:fs';
import { join } from 'node:path';

const trigger = process.env.AE_E2E_TRIGGER
  ?? join(process.env.TMPDIR ?? '/tmp', 'aepic-e2e.trigger');
const result = trigger + '.result';

const FIRST_TIMEOUT_MS = 90_000; // AE launch + plugin load + panel open
const CMD_TIMEOUT_MS = 15_000;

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

// --- protocol smoke -------------------------------------------------------

// state: plugin published its UI snapshot
let res = await cmd('state', FIRST_TIMEOUT_MS);
if (expectOk(res, 'state')) {
  try {
    const s = JSON.parse(payload(res));
    if (typeof s.status !== 'string' || typeof s.layer_name !== 'string') {
      console.log('FAIL  state payload missing status/layer_name');
      failures++;
    } else {
      console.log(`PASS  state -> ${payload(res)}`);
    }
  } catch {
    console.log('FAIL  state payload is not JSON');
    failures++;
  }
}

// invoke ping: named invoker round-trip
res = await cmd('invoke ping');
if (expectOk(res, 'invoke ping') && payload(res) !== '{"pong":true}') {
  console.log(`FAIL  ping payload: ${payload(res)}`);
  failures++;
} else if (res?.startsWith('ok ')) {
  console.log('PASS  invoke ping');
}

// invoke new_project / new_comp: TS-bridge route sets up AE state
res = await cmd('invoke new_project');
if (expectOk(res, 'invoke new_project')) console.log('PASS  invoke new_project');

res = await cmd('invoke new_comp {"name":"E2E Comp","width":320,"height":240,"duration":10}');
if (expectOk(res, 'invoke new_comp')) {
  try {
    const v = JSON.parse(payload(res));
    if (v.created_comp === true) console.log('PASS  invoke new_comp');
    else {
      console.log(`FAIL  new_comp payload: ${payload(res)}`);
      failures++;
    }
  } catch {
    console.log('FAIL  new_comp payload is not JSON');
    failures++;
  }
}

// invoke create_null: AEGP route through the plugin
res = await cmd('invoke create_null {"name":"E2E Smoke"}');
if (expectOk(res, 'invoke create_null')) {
  try {
    const v = JSON.parse(payload(res));
    if (v.created === 'E2E Smoke') console.log('PASS  invoke create_null');
    else {
      console.log(`FAIL  create_null payload: ${payload(res)}`);
      failures++;
    }
  } catch {
    console.log('FAIL  create_null payload is not JSON');
    failures++;
  }
}

// click: CPUI input path (route A)
res = await cmd('click 100 100');
if (res?.startsWith('ok')) console.log('PASS  click'); else { failures++; }

// key: synthetic keyDown through the real dispatch path
res = await cmd('key tab');
if (res?.startsWith('ok')) console.log('PASS  key tab'); else { failures++; }

// negative: unknown invoker must surface a structured error
res = await cmd('invoke definitely_not_registered');
if (res?.startsWith('err ')) console.log('PASS  error path'); else { failures++; }

// state again: still healthy after inputs
res = await cmd('state');
if (expectOk(res, 'state (post-input)')) console.log('PASS  state post-input');

console.log(failures === 0 ? '\nE2E PASS' : `\nE2E FAIL (${failures})`);
process.exit(failures === 0 ? 0 : 1);
