import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { createContext, SourceTextModule, SyntheticModule } from "node:vm";

// Run the actual Starter script without a filesystem channel or a live host.
const source = readFileSync(new URL("../../crates/aepic-cli/template/tests/smoke.mjs", import.meta.url), "utf8");
const rects = Object.fromEntries([
  "name_input", "create_button", "nav_components", "catalog_checkbox",
  "catalog_button", "catalog_reset", "nav_labels", "label_7", "label_0",
].map((key, i) => [key, { x: i * 20, y: 0, w: 10, h: 10 }]));

function layerHost() {
  let layers = [], selection = [];
  const history = [];
  function create(name) {
    history.push(structuredClone(layers));
    layers.unshift({ name, label: 0, locked: false });
    return { created: name };
  }
  function selected() {
    return layers.filter(layer => selection.includes(layer.name));
  }
  function apply(label) {
    if (!Number.isInteger(label) || label < 0 || label > 16) return "err invalid label slot";
    if (!selected().length) return "err no layers selected";
    history.push(structuredClone(layers));
    const editable = selected().filter(layer => !layer.locked);
    for (const layer of editable) layer.label = label;
    return { applied: editable.length, skipped_locked: selected().length - editable.length };
  }
  function reply(line) {
    if (line === "invoke comp_layer_count") return { layers: layers.length };
    if (line === "invoke comp_info") return { name: "E2E Comp", width: 320, height: 240, layerCount: layers.length };
    if (line === "invoke layer_labels") return { labels: layers.map(l => `${l.name}=${l.label}`).join(";") };
    if (line === "invoke comp_layer_names" || line.startsWith("invoke layers_by_name ")) {
      return { names: layers.map(l => l.name).join(";") };
    }
    if (line === "key_text tab") return "ok";
    if (line === "key_os z cmd") {
      assert.ok(history.length);
      layers = history.pop();
      return "ok";
    }
    if (line === "click 145 5" || line === "click 165 5") {
      apply(line === "click 145 5" ? 7 : 0);
      return "ok";
    }
    const match = /^invoke (create_null|select_layers|apply_label|set_layer_locked) (.+)$/.exec(line);
    if (!match) return;
    const args = JSON.parse(match[2]);
    switch (match[1]) {
      case "create_null": return create(args.name);
      case "select_layers":
        selection = args.names;
        return { selected: selected().length };
      case "apply_label": return apply(args.label);
      case "set_layer_locked":
        layers.find(l => l.name === args.name).locked = args.locked;
        return { name: args.name, locked: args.locked };
    }
  }
  return { reply, selected, create };
}

async function run(fault) {
  const widgets = structuredClone(rects);
  if (fault === "missing button coordinate") delete widgets.create_button.x;
  if (fault === "missing input coordinate") delete widgets.name_input.y;
  if (fault === "rounded outside") widgets.name_input.w = 1;
  let time = 0, count = 0, name = "", fullReads = 0, clicks = 0;
  const catalogCase = fault.startsWith("catalog:");
  const host = layerHost();
  let checked = catalogCase, view = "labels", result = Buffer.alloc(0);
  if (catalogCase) clicks = 3;
  const logs = [];
  const commands = [];
  let faultIndex = -1, selectionReads = 0;
  function inject(value) {
    if (faultIndex < 0) faultIndex = commands.length;
    return value;
  }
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
    if (catalogCase) {
      if (faultIndex < 0) {
        if (fault === "catalog:missing count" && line === "invoke comp_layer_count" && commands.includes("click 25 5")) {
          return inject({});
        }
        if (fault === "catalog:missing labels" && line === "invoke layer_labels" && commands.includes("click 145 5")) {
          return inject({});
        }
        if (line === "invoke layer_labels" && commands.includes("click 145 5")) {
          if (fault === "catalog:malformed labels") return inject({ labels: "garbage" });
          if (fault === "catalog:changed control") return inject({ labels: "Control=7;Second=7;e2e-null=7" });
          if (fault === "catalog:prior labels") return inject({ labels: "Control=6;Second=4;e2e-null=2" });
        }
        if (fault === "catalog:contradictory counts" && line === 'invoke apply_label {"label":2}') {
          return inject({ applied: 1, skipped_locked: 1 });
        }
        if (fault === "catalog:poll error" && line === "invoke comp_layer_count" && commands.includes("click 25 5")) {
          return inject("err read failed");
        }
        if (fault === "catalog:selection refused" && line === 'invoke select_layers {"names":["Control"]}' &&
            commands.includes("click 165 5")) return inject("err no selection");
        if (fault === "catalog:lock refused" && line.startsWith("invoke set_layer_locked ")) return inject("err lock failed");
        if (fault === "catalog:wrong count" && line === 'invoke apply_label {"label":9}') {
          return inject({ applied: 2, skipped_locked: 0 });
        }
      }
      if (fault === "catalog:null creation" && line.startsWith("invoke create_null ")) return null;
      if (fault === "catalog:wrong comp" && line === "invoke comp_info") return { name: "Probe" };
      if (fault === "catalog:tab refused" && line === "key_text tab") return "err refused";
      if (fault === "catalog:undo refused" && line === "key_os z cmd") return "err refused";
      const response = host.reply(line);
      if (response !== undefined) return response;
    }
    if (line === "invoke comp_layer_count") return { layers: 0 };
    if (line === "invoke comp_context") return {};
    if (line === "invoke session_end") {
      if (fault === "catalog:saved") return "err E2E fixture requires an unsaved project";
      return { closed: fault !== "catalog:close refused" };
    }
    if (line === "invoke definitely_not_registered") return "err missing";
    if (line === "state") {
      if (fault === "catalog:pending" && faultIndex < 0) {
        return inject({ view: "labels", target: "pending", comp: null, active_item: false });
      }
      if (fault === "catalog:state error" && faultIndex < 0) return inject("err unavailable");
      if (name === "e2e-null") fullReads++;
      const stale = fault === "final mismatch" && fullReads === 2 ||
        fault === "stale name" && commands.includes("invoke comp_layer_count");
      const changed = fault === "changed comp" && commands.includes("invoke comp_layer_count");
      let focused = commands.includes("click 5 5") && fault !== "ignored focus" &&
        !(fault === "lost focus" && name === "e");
      if (commands.includes("click 25 5")) {
        focused = fault === "catalog:stuck focus" ||
          (["catalog:tab refused", "catalog:tab needed"].includes(fault) && !commands.includes("key_text tab"));
        if (fault === "catalog:unknown focus") focused = undefined;
        if (fault === "catalog:refocused" && commands.includes("click 145 5") && faultIndex < 0) {
          focused = inject(true);
        }
      }
      const staleView = fault === "catalog:wrong view" && commands.includes("click 65 5");
      const state = {
        name_input_focused: focused,
        active_item: fault !== "recent only", selection: "ready", layers: host.selected(),
        comp: changed ? "Other" : "E2E Comp", view: staleView ? "labels" : view, rects: widgets,
        layer_name: stale ? "other" : name, catalog: { checked, clicks },
      };
      if (fault === "catalog:changed selection" && state.layers.length === 2 && ++selectionReads === 2) {
        return inject({ ...state, layers: state.layers.slice(1) });
      }
      if (faultIndex < 0) {
        if (fault === "catalog:delayed clear") {
          const prior = { ...state, layer_name: "Initial name" };
          if (!commands.includes("key_text backspace")) return prior;
          return inject(prior);
        }
        if (fault === "catalog:before clear" && commands.at(-2) === "key_text a cmd") return inject({ ...state, layer_name: "foreign" });
        if (fault === "catalog:after clear" && commands.at(-2) === "key_text backspace") return inject({ ...state, layer_name: "foreign" });
        if (name === "e2" && fault === "catalog:wrong prefix") return inject({ ...state, layer_name: "en" });
        if (name === "e2" && fault === "catalog:missing prefix") return inject({ ...state, layer_name: null });
        if (name === "e2" && fault === "catalog:prior prefix") return inject({ ...state, layer_name: "e" });
      }
      return state;
    }
    if (line === "click 5 5") return fault === "focus" ? "err rejected" : "ok";
    if (line === "key_text a cmd") return fault === "select all" ? inject("err rejected") : "ok";
    if (line === "key_text backspace") return fault === "clear" ? inject("err rejected") : "ok";
    if (/^key_text .$/.test(line)) {
      if (line === "key_text 2" && fault === "reject") return inject("err rejected");
      if (line !== "key_text 2" || fault !== "drop") name += line.at(-1);
      return line === "key_text 2" && fault === "malformed" ? inject("okay") : "ok";
    }
    if (line === "click 25 5" && fault === "control") throw stopped;
    if (line === "click 25 5" && fault === "create refused") return "err fixture refusal";
    if (line === "click 25 5" && catalogCase) {
      host.create(name);
      return "ok";
    }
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

  let pending = "";
  let inode = 1n, onExit;
  const stat = () => ({ dev: 1n, ino: inode, size: BigInt(result.length), isFile: () => true });
  const extra = 'ok {"items":0,"comps":0}\n';
  if (fault === "initial residue") result = Buffer.from(extra);
  const fs = {
    writeFileSync(_, line, options) {
      if (fault === "occupied trigger" && options?.flag === "wx") {
        throw Object.assign(new Error("busy"), { code: "EEXIST" });
      }
      const value = reply(line.trim());
      if (fault === "extra baseline" && line === "invoke ae_counts\n") {
        result = Buffer.concat([result, Buffer.from('ok {"items":1,"comps":0}\n')]);
        return;
      }
      const text = typeof value === "string" ? value : `ok ${JSON.stringify(value)}`;
      const firstSplit = commands.length === 1 &&
        ["catalog:split response", "early fragment", "replaced fragment", "short read"].includes(fault);
      const secondSplit = line === "invoke ae_counts\n" && commands.length === 2 &&
        ["catalog:split counts", "early counts", "replaced counts"].includes(fault);
      if (firstSplit || secondSplit) {
        result = Buffer.concat([result, Buffer.from(text.slice(0, 5))]);
        pending = text.slice(5) + "\n";
        return;
      }
      if (fault === "catalog:delayed second" && commands.length === 2) {
        pending = text + "\n";
        return;
      }
      result = Buffer.concat([result, Buffer.from(`${text}\n`)]);
      if (commands.length === 1 && ["extra baseline", "trailing fragment"].includes(fault)) {
        result = Buffer.concat([result, Buffer.from(fault === "extra baseline" ? extra : "o")]);
      }
      if (fault === "truncated" && commands.length === 2) result = Buffer.from("ok\n");
    },
    lstatSync(path) {
      if (path === "memory") {
        return fault === "unconsumed trigger" || (pending && ["early fragment", "early counts", "catalog:delayed second"].includes(fault))
          ? { size: 1n }
          : undefined;
      }
      assert.equal(path, "memory.result");
      if (!result.length) return undefined;
      if (fault === "shrink during inspection") return { ...stat(), size: BigInt(result.length + 1) };
      return fault === "symlink result" ? { ...stat(), isFile: () => false } : stat();
    },
    fstatSync: () => ({ ...stat(), ino: 1n }),
    constants: { O_RDONLY: 0, O_NOFOLLOW: 0x100, O_NONBLOCK: 0x4 },
    openSync: () => 1, closeSync() {},
    readSync: (_, buf, offset, size, pos) =>
      result.copy(buf, offset, pos, pos + (fault === "short read" ? 3 : size)),
  };
  const context = createContext({
    Buffer, performance: { now: () => time },
    Date: { now() { throw new Error("wall clock used for elapsed time"); } },
    console: { log(...args) {
      const text = args.join(" ");
      logs.push(text);
      if (text.includes("session_begin  ->")) {
        if (fault === "deadline before second request") time = 1;
        if (fault === "between requests") result = Buffer.concat([result, Buffer.from(extra)]);
        if (fault === "replaced between requests") inode++;
        if (fault === "disappeared") result = Buffer.alloc(0);
      }
    } },
    setTimeout(fn, ms) {
      time += ms;
      if (pending) {
        result = Buffer.concat([result, Buffer.from(pending)]);
        if (fault === "replaced fragment" || fault === "replaced counts") inode++;
        pending = "";
      }
      fn();
    },
    process: {
      platform: "darwin",
      versions: { uv: fault === "old libuv" ? "1.47.0" : fault === "unknown libuv major" ? "2.0.0" : "1.48.0" },
      env: { AE_E2E_TRIGGER: "memory",
        AE_E2E_DEADLINE_NS: fault === "invalid deadline" ? "invalid" :
          ["deadline before second request", "old libuv", "unknown libuv major"].includes(fault) ? "1000000" : undefined },
      hrtime: { bigint: () => BigInt(time) * 1_000_000n },
      on(event, callback) { assert.equal(event, "exit"); onExit = callback; },
      exit(code) { exitCode = code; onExit?.(); throw stopped; },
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
  assert.ok(commands.filter(line => line === "invoke session_end").length <= 1);
  return { commands, exitCode, logs, faultIndex };
}

for (const [fault, expected] of [
  ["initial residue", []],
  ["deadline before second request", ["invoke session_begin"]],
  ["invalid deadline", []],
  ["old libuv", []],
  ["unknown libuv major", []],
  ["occupied trigger", []],
  ["extra baseline", ["invoke session_begin"]],
  ["trailing fragment", ["invoke session_begin"]],
  ["unconsumed trigger", ["invoke session_begin"]],
  ["early fragment", ["invoke session_begin"]],
  ["replaced fragment", ["invoke session_begin"]],
  ["early counts", ["invoke session_begin", "invoke ae_counts"]],
  ["replaced counts", ["invoke session_begin", "invoke ae_counts"]],
  ["replaced between requests", ["invoke session_begin"]],
  ["short read", ["invoke session_begin"]],
  ["shrink during inspection", ["invoke session_begin"]],
  ["symlink result", ["invoke session_begin"]],
  ["between requests", ["invoke session_begin"]],
  ["disappeared", ["invoke session_begin"]],
  ["truncated", ["invoke session_begin", "invoke ae_counts"]],
]) {
  test(`${fault}: stop the channel without even sending cleanup`, async () => {
    const { commands, exitCode, logs } = await run(fault);
    assert.equal(exitCode, 1);
    assert.deepEqual(commands, expected);
    assert.ok(logs.some(line => line.startsWith("FAIL  response channel:")));
  });
}

test("a single split response completes without resending the request", async () => {
  const { commands, exitCode } = await run("catalog:split response");
  assert.equal(exitCode, 0);
  assert.equal(commands.filter(line => line === "invoke session_begin").length, 1);
});

test("a pending second request can leave the first reply unchanged", async () => {
  const { commands, exitCode } = await run("catalog:delayed second");
  assert.equal(exitCode, 0);
  assert.equal(commands.filter(line => line.startsWith("invoke new_comp ")).length, 1);
});

test("split counts append to the first response without resending", async () => {
  const { commands, exitCode } = await run("catalog:split counts");
  assert.equal(exitCode, 0);
  assert.deepEqual(commands.slice(0, 2), ["invoke session_begin", "invoke ae_counts"]);
  assert.ok(commands[2].startsWith("invoke new_comp "));
});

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

function assertOnlyDiagnosticsAndClose(commands, faultIndex) {
  assert.ok(faultIndex > 0);
  const tail = commands.slice(faultIndex);
  assert.deepEqual(tail.filter(line => !["state", "invoke comp_context"].includes(line)), ["invoke session_end"]);
}

for (const fault of ["focus", "ignored focus", "lost focus", "recent only", "select all", "clear", "reject", "drop", "malformed",
  "final mismatch", "stale name", "changed comp", "comp rejected", "wrong counts",
  "missing button coordinate", "missing input coordinate", "rounded outside", "null comp result"]) {
  test(`${fault}: diagnose and close without dependent writes`, async () => {
    const { commands, exitCode, faultIndex } = await run(fault);
    assert.equal(exitCode, 1);
    assert.ok(commands.includes("invoke comp_context"));
    assert.equal(commands.at(-1), "invoke session_end");
    assert.equal(commands.includes("click 25 5"), false);
    assert.equal(commands.includes("click 45 5"), false);
    if (["select all", "clear", "reject", "malformed"].includes(fault)) {
      assertOnlyDiagnosticsAndClose(commands, faultIndex);
    }
    if (fault === "ignored focus") assert.equal(commands.some(line => line.startsWith("key")), false);
    if (fault === "lost focus") assert.equal(commands.includes("key_text 2"), false);
    if (["comp rejected", "wrong counts", "null comp result", "recent only", "rounded outside"].includes(fault)) {
      assert.equal(commands.some(line => /^(click |key)/.test(line)), false);
    }
  });
}

for (const fault of ["before clear", "after clear", "wrong prefix", "missing prefix", "poll error", "missing count", "missing labels", "malformed labels", "changed control", "contradictory counts",
  "state error", "changed selection", "selection refused", "lock refused", "wrong count", "refocused"]) {
  test(`${fault}: no input, mutation or restoration after uncertainty`, async () => {
    const { commands, exitCode, faultIndex } = await run(`catalog:${fault}`);
    assert.equal(exitCode, 1);
    assertOnlyDiagnosticsAndClose(commands, faultIndex);
  });
}

test("only the exact previous label set can be retried before Undo", async () => {
  const { commands, exitCode, faultIndex } = await run("catalog:prior labels");
  assert.ok(faultIndex > 0);
  assert.equal(commands[faultIndex], "invoke layer_labels");
  assert.equal(exitCode, 0);
});

test("a refused create click stops later inputs", async () => {
  const { commands, exitCode } = await run("create refused");
  assert.equal(exitCode, 1);
  assert.equal(commands.filter(line => /^(click|key)/.test(line)).at(-1), "click 25 5");
});

for (const fault of ["null creation", "wrong comp", "tab refused", "stuck focus", "unknown focus", "undo refused"]) {
  test(`${fault}: stop before labels and catalog`, async () => {
    const { commands, exitCode } = await run(`catalog:${fault}`);
    assert.equal(exitCode, 1);
    assert.equal(commands.includes("key_os z cmd"), fault === "undo refused");
    assert.equal(commands.includes("key_text tab"), ["tab refused", "stuck focus"].includes(fault));
    assert.equal(commands.some(line => line.startsWith("invoke apply_label ")), false);
    assert.equal(commands.includes("click 45 5"), false);
    assert.equal(commands.at(-1), "invoke session_end");
  });
}

test("release remaining input focus once and verify it before OS Undo", async () => {
  const { commands, exitCode } = await run("catalog:tab needed");
  assert.equal(exitCode, 0);
  assert.equal(commands.filter(line => line === "key_text tab").length, 1);
  const tab = commands.indexOf("key_text tab");
  assert.deepEqual(commands.slice(tab, tab + 3), ["key_text tab", "state", "key_os z cmd"]);
});

test("wait for a resolved target, then observe true to false and 3 to 4 to 0", async () => {
  const { commands, logs, exitCode, faultIndex } = await run("catalog:pending");
  assert.ok(faultIndex > 0);
  assert.equal(commands[faultIndex], "state");
  assert.equal(commands.includes("key_text tab"), false);
  const failures = logs.filter(line => line.startsWith("FAIL"));
  assert.equal(exitCode, 0, failures.join("\n"));
  assert.equal(logs.filter(line => /^e2e: fixture ready \(\d+\.\dms after smoke start\)$/.test(line)).length, 1);
  assert.deepEqual(commands.filter(line => line.startsWith("click ")).slice(4),
    ["click 45 5", "click 65 5", "click 85 5", "click 105 5", "click 125 5"]);
});

for (const fault of ["catalog:saved", "catalog:close refused"]) {
  test(`${fault}: refuse a false pass without retrying closure`, async () => {
    const { commands, exitCode, logs } = await run(fault);
    assert.equal(commands.at(-1), "invoke session_end");
    assert.equal(exitCode, 1);
    assert.ok(logs.includes("FAIL  session_end did not confirm closure"));
    assert.ok(!logs.some(line => line.includes("E2E PASS")));
  });
}

for (const fault of ["catalog:ignored checkbox", "catalog:wrong view", "catalog:double"]) {
  test(`${fault}: no dependent catalog actions`, async () => {
    const { commands, logs } = await run(fault);
    assert.ok(logs.some(line => line.startsWith("FAIL")));
    assert.ok(commands.includes("click 65 5"));
    assert.equal(commands.includes("click 85 5"), fault === "catalog:double");
    assert.equal(commands.includes("click 105 5"), false);
    assert.equal(commands.at(-1), "invoke session_end");
  });
}

test("wait for a delayed clear without repeating Backspace", async () => {
  const { commands, exitCode, faultIndex } = await run("catalog:delayed clear");
  assert.equal(exitCode, 0);
  assert.equal(commands.filter(line => line === "key_text backspace").length, 1);
  assert.deepEqual(commands.slice(faultIndex - 2, faultIndex + 2),
    ["key_text backspace", "state", "state", "key_text e"]);
});

test("only the exact prior prefix can be retried", async () => {
  const { commands, exitCode, faultIndex } = await run("catalog:prior prefix");
  assert.ok(faultIndex > 0);
  assert.equal(exitCode, 0);
  assert.equal(commands.filter(line => line === "key_text 2").length, 1);
});
