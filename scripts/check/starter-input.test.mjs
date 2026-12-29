import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { createContext, SourceTextModule, SyntheticModule } from "node:vm";

// Run the actual Starter script without a filesystem channel or a live host.
const source = readFileSync(new URL("../../crates/aepic-cli/template/tests/smoke.mjs", import.meta.url), "utf8");
const rects = Object.fromEntries([
  "name_input", "create_button", "nav_components", "catalog_checkbox",
  "catalog_button", "catalog_reset", "nav_labels", "label_7",
].map((key, i) => [key, { x: i * 20, y: 0, w: 10, h: 10 }]));

async function run(fault) {
  const widgets = structuredClone(rects);
  if (fault === "missing button coordinate") delete widgets.create_button.x;
  if (fault === "missing input coordinate") delete widgets.name_input.y;
  let time = 0, count = 0, name = "", fullReads = 0, clicks = 0;
  const catalogCase = fault.startsWith("catalog:");
  let checked = catalogCase, view = "labels", result = Buffer.alloc(0);
  if (catalogCase) clicks = 3;
  const logs = [];
  const commands = [];
  const stopped = new Error("fixture complete");
  let exitCode;

  function reply(line) {
    commands.push(line);
    if (line === "invoke session_begin") return { session: "begun" };
    if (line === "invoke ae_counts" && count === 0) {
      if (fault === "baseline rejected") return "err unavailable";
      if (fault === "baseline malformed") return "ok {";
      if (fault === "baseline occupied") return { items: 1, comps: 1 };
    }
    if (line === "invoke ae_counts") return { items: count, comps: fault === "wrong counts" ? 0 : count };
    if (line.startsWith("invoke new_comp ") && count === 0) {
      count++;
      if (fault === "null comp result") return null;
      return fault === "comp rejected" ? "err rejected" : { created_comp: true };
    }
    if (line === "invoke comp_layer_count") return { layers: 0 };
    if (line === "invoke comp_context") return {};
    if (line === "invoke session_end") return { closed: true };
    if (line === "invoke definitely_not_registered") return "err missing";
    if (line === "state") {
      if (name === "e2e-null") fullReads++;
      const stale = fault === "final mismatch" && fullReads === 2 ||
        fault === "stale name" && commands.includes("invoke comp_layer_count");
      const changed = fault === "changed comp" && commands.includes("invoke comp_layer_count");
      const focused = commands.includes("click 5 5") && fault !== "ignored focus" &&
        !(fault === "lost focus" && name === "e");
      const staleView = fault === "catalog:wrong view" && commands.includes("click 65 5");
      return {
        name_input_focused: focused,
        comp: changed ? "Other" : "E2E Comp", view: staleView ? "labels" : view, rects: widgets,
        layer_name: stale ? "other" : name, catalog: { checked, clicks },
      };
    }
    if (line === "click 5 5") return fault === "focus" ? "err rejected" : "ok";
    if (line === "key a cmd") return fault === "select all" ? "err rejected" : "ok";
    if (line === "key backspace") return fault === "clear" ? "err rejected" : "ok";
    if (/^key .$/.test(line)) {
      if (line === "key 2" && fault === "reject") return "err rejected";
      if (line !== "key 2" || fault !== "drop") name += line.slice(4);
      return line === "key 2" && fault === "malformed" ? "okay" : "ok";
    }
    if (line === "click 25 5" && fault === "control") throw stopped;
    // Isolate the catalog without emulating layer creation or Undo.
    if (line === "click 25 5" && catalogCase) return "err fixture refusal";
    if (line === "click 45 5") view = "components";
    else if (line === "click 65 5") {
      if (fault !== "catalog:ignored checkbox") checked = !checked;
    }
    else if (line === "click 85 5") clicks += fault === "catalog:double" ? 2 : 1;
    else if (line === "click 105 5") clicks = 0;
    else if (line === "click 125 5") view = "labels";
    else assert.fail(`unexpected command: ${line}`);
    return "ok";
  }

  const fs = {
    writeFileSync(_, line) {
      const value = reply(line.trim());
      const text = typeof value === "string" ? value : `ok ${JSON.stringify(value)}`;
      result = Buffer.concat([result, Buffer.from(`${text}\n`)]);
    },
    existsSync: () => true, statSync: () => ({ size: result.length }),
    openSync: () => 1, closeSync() {},
    readSync: (_, buf, offset, size, pos) => result.copy(buf, offset, pos, pos + size),
  };
  const context = createContext({
    Buffer, Date: { now: () => time }, console: { log: (...args) => logs.push(args.join(" ")) },
    setTimeout(fn, ms) { time += ms; fn(); },
    process: {
      env: { AE_E2E_TRIGGER: "memory" },
      exit(code) { exitCode = code; throw stopped; },
    },
  });
  const script = new SourceTextModule(source, { context });
  await script.link((id) => {
    assert.equal(id, "node:fs");
    return new SyntheticModule(Object.keys(fs), function () {
      for (const [name, value] of Object.entries(fs)) this.setExport(name, value);
    }, { context });
  });
  await assert.rejects(script.evaluate(), (error) => error === stopped);
  return { commands, exitCode, logs };
}

test("verified input reaches the create button", async () => {
  const { commands } = await run("control");
  assert.equal(commands.at(-1), "click 25 5");
});

for (const fault of ["baseline rejected", "baseline malformed", "baseline occupied"]) {
  test(`${fault}: diagnose without changing or closing the project`, async () => {
    const { commands, exitCode } = await run(fault);
    assert.equal(exitCode, 1);
    assert.deepEqual(commands, [
      "invoke session_begin", "invoke ae_counts", "invoke comp_context", "state",
    ]);
  });
}

for (const fault of ["focus", "ignored focus", "lost focus", "select all", "clear", "reject", "drop", "malformed",
  "final mismatch", "stale name", "changed comp", "comp rejected", "wrong counts",
  "missing button coordinate", "missing input coordinate", "null comp result"]) {
  test(`${fault}: diagnose and close without dependent writes`, async () => {
    const { commands, exitCode } = await run(fault);
    assert.equal(exitCode, 1);
    assert.ok(commands.includes("invoke comp_context"));
    assert.equal(commands.at(-1), "invoke session_end");
    assert.equal(commands.includes("click 25 5"), false);
    assert.equal(commands.includes("click 45 5"), false);
    if (fault === "ignored focus") assert.equal(commands.some(line => line.startsWith("key ")), false);
    if (fault === "lost focus") assert.equal(commands.includes("key 2"), false);
    if (["comp rejected", "wrong counts", "null comp result"].includes(fault)) {
      assert.equal(commands.some(line => /^(click|key) /.test(line)), false);
    }
  });
}

test("catalog observes true to false and 3 to 4 to 0", async () => {
  const { commands, logs, exitCode } = await run("catalog:resumed");
  assert.equal(exitCode, 1);
  const failures = logs.filter(line => line.startsWith("FAIL"));
  assert.equal(failures.length, 1, failures.join("\n"));
  assert.match(failures[0], /fixture refusal/);
  assert.deepEqual(commands.filter(line => line.startsWith("click ")).slice(2),
    ["click 45 5", "click 65 5", "click 85 5", "click 105 5", "click 125 5"]);
});

for (const fault of ["catalog:ignored checkbox", "catalog:wrong view", "catalog:double"]) {
  test(`${fault}: no dependent catalog actions`, async () => {
    const { commands, logs } = await run(fault);
    assert.ok(logs.filter(line => line.startsWith("FAIL")).length >= 2);
    assert.ok(commands.includes("click 65 5"));
    assert.equal(commands.includes("click 85 5"), fault === "catalog:double");
    assert.equal(commands.includes("click 105 5"), false);
    assert.equal(commands.at(-1), "invoke session_end");
  });
}
