import { expect, test } from "bun:test";
import {
  existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync,
  unlinkSync, writeFileSync,
} from "node:fs";
import { join } from "node:path";
import { runStarter, type StarterSession } from "./starter-acceptance.mts";

function fixture(check: (session: StarterSession, calls: string[], installed: string) => void) {
  const runs = join(import.meta.dir, "../../.tmp/runs");
  mkdirSync(runs, { recursive: true });
  const root = mkdtempSync(join(runs, "starter-test-"));
  try {
    const bundle = join(root, "Demo.bundle");
    const plugins = join(root, "plugins");
    const installed = join(plugins, "Demo.bundle");
    for (const path of [bundle, plugins]) mkdirSync(path);
    writeFileSync(join(bundle, "binary"), "candidate");
    writeFileSync(join(plugins, "unrelated"), "keep");
    const calls: string[] = [];
    let marker: string | undefined;
    const session: StarterSession = {
      bundle, plugins, scratch: root,
      authorize: () => "authorized",
      verifyTarget: () => "owned",
      perform(step, protocol) {
        calls.push(step);
        expect(readFileSync(join(installed, "binary"), "utf8")).toBe("candidate");
        if (step === "launch" && protocol) {
          marker = join(protocol, "ready");
          writeFileSync(marker, "fixture", { flag: "wx" });
        }
        return "confirmed";
      },
      stop() {
        calls.push("stop");
        if (marker) unlinkSync(marker);
        return "recovered";
      },
      quarantine() { calls.push("quarantine"); },
    };
    check(session, calls, installed);
    expect(readFileSync(join(plugins, "unrelated"), "utf8")).toBe("keep");
    if (!calls.includes("quarantine")) expect(existsSync(join(root, "protocol"))).toBe(false);
  } finally {
    rmSync(root, { recursive: true });
  }
}

const expected = {
  normal: ["launch", "verify-loaded", "begin", "fixture", "capture", "panel-input",
    "scroll", "resize", "timeline", "dom", "undo", "end", "stop"],
  e2e: ["launch", "verify-ready", "begin", "fixture", "protocol-input", "dom", "key_os", "end", "stop"],
};

for (const mode of ["normal", "e2e"] as const) {
  test(`${mode}: no adapter or incomplete permission set cannot deploy`, () => {
    expect(() => runStarter(mode)).toThrow("BLOCKED");
    const operations = ["deploy", ...expected[mode], "restore"];
    if (mode === "e2e") operations.push("protocol-files");
    for (const denied of operations) {
      fixture((session, calls, installed) => {
        session.authorize = (_, op) => op === denied ? "denied" : "authorized";
        expect(() => runStarter(mode, session)).toThrow(`BLOCKED: ${denied}`);
        expect(calls).toEqual([]);
        expect(existsSync(installed)).toBe(false);
      });
    }
  });

  test(`${mode}: confirm the complete scenario and restore`, () => {
    fixture((session, calls) => {
      runStarter(mode, session);
      expect(calls).toEqual(expected[mode]);
      expect(readdirSync(session.plugins)).toEqual(["unrelated"]);
    });
  });
}

test("a target change after deployment prevents launch", () => {
  fixture((session, calls, installed) => {
    session.verifyTarget = () => existsSync(installed) ? "unknown" : "owned";
    expect(() => runStarter("e2e", session)).toThrow("target changed");
    expect(calls).toEqual([]);
    expect(existsSync(installed)).toBe(false);
  });
});

for (const failure of ["verify-ready", "begin", "protocol-input", "key_os"]) {
  test(`${failure}: no further action or retry, recover the fixture`, () => {
    fixture((session, calls, installed) => {
      const perform = session.perform;
      session.perform = (step, dir) => {
        perform(step, dir);
        if (step === failure) return step === "begin" ? "refused" : "unknown";
        return "confirmed";
      };
      expect(() => runStarter("e2e", session)).toThrow(`unconfirmed: ${failure}`);
      expect(calls).toEqual([...expected.e2e.slice(0, expected.e2e.indexOf(failure) + 1), "stop"]);
      expect(existsSync(installed)).toBe(false);
    });
  });
}

test("never overwrite a colliding installation", () => {
  fixture((session, calls, installed) => {
    writeFileSync(installed, "foreign");
    expect(() => runStarter("e2e", session)).toThrow("EEXIST");
    expect(readFileSync(installed, "utf8")).toBe("foreign");
    expect(calls).toEqual([]);
  });
});

test("unexpected files survive cleanup and prevent reuse", () => {
  fixture((session, calls, installed) => {
    session.stop = () => {
      writeFileSync(join(installed, "foreign"), "keep");
      return "recovered";
    };
    expect(() => runStarter("normal", session)).toThrow("CLEANUP_PENDING");
    expect(readFileSync(join(installed, "foreign"), "utf8")).toBe("keep");
    expect(calls.at(-1)).toBe("quarantine");
    expect(() => runStarter("normal", session)).toThrow("BLOCKED");
  });
});

test("unknown termination leaves the installation quarantined", () => {
  fixture((session, calls, installed) => {
    session.stop = () => "unknown";
    expect(() => runStarter("e2e", session)).toThrow("CLEANUP_PENDING");
    expect(existsSync(installed)).toBe(true);
    expect(calls.at(-1)).toBe("quarantine");
  });
});

test("a replaced executable is not removed", () => {
  fixture((session, calls, installed) => {
    const binary = join(installed, "binary");
    session.stop = () => {
      unlinkSync(binary);
      writeFileSync(binary, "replacement");
      return "recovered";
    };
    expect(() => runStarter("normal", session)).toThrow("CLEANUP_PENDING");
    expect(readFileSync(binary, "utf8")).toBe("replacement");
    expect(calls.at(-1)).toBe("quarantine");
  });
});

test("launch exception is not retried and still requires recovery", () => {
  fixture((session, calls, installed) => {
    session.perform = (step) => {
      calls.push(step);
      throw new Error("transport failed");
    };
    expect(() => runStarter("normal", session)).toThrow("transport failed");
    expect(calls).toEqual(["launch", "stop"]);
    expect(existsSync(installed)).toBe(false);
  });
});
