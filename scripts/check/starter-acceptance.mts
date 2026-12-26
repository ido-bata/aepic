// Starter-specific handoff only. The upstream executor owns deadlines,
// containment, target attribution and durable quarantine (ae-a8n #636/#675).
import { copyFileSync, constants, lstatSync, mkdirSync, readdirSync, rmdirSync, unlinkSync } from "node:fs";
import { basename, join } from "node:path";

const scenarios = {
  normal: ["launch", "verify-loaded", "begin", "fixture", "capture", "panel-input",
    "scroll", "resize", "timeline", "dom", "undo", "end"],
  e2e: ["launch", "verify-ready", "begin", "fixture", "protocol-input", "dom", "key_os", "end"],
} as const;

type Scenario = keyof typeof scenarios;
type Step = (typeof scenarios)[Scenario][number];
type Operation = Step | "deploy" | "protocol-files" | "stop" | "restore";

// All paths and actions must be bound to one upstream-exclusive environment
// and verified artifact. No CLI arguments or environment variables grant access.
export interface StarterSession {
  readonly bundle: string;
  readonly plugins: string;
  readonly scratch: string;
  authorize(scenario: Scenario, operation: Operation): "authorized" | "denied";
  verifyTarget(): "owned" | "unknown";
  perform(step: Step, protocolDir?: string): "confirmed" | "refused" | "unknown";
  // Return only after the owned session is stopped and its files are quiescent.
  stop(): "recovered" | "unknown";
  quarantine(reason: string): void;
}

// Only create new entries. Never replace a pre-existing plug-in or remove
// unexpected files, even when recovering from a partial copy.
class Placement {
  private readonly checks: (() => void)[] = [];
  private readonly undo: (() => void)[] = [];
  private untracked = false;

  private remember(path: string, directory: boolean) {
    this.untracked = true;
    const original = lstatSync(path, { bigint: true });
    this.checks.push(() => {
      const current = lstatSync(path, { bigint: true });
      if (current.dev !== original.dev || current.ino !== original.ino ||
          (!directory && current.ctimeNs !== original.ctimeNs)) {
        throw new Error("placement identity changed");
      }
    });
    this.undo.push(() => {
      if (directory) rmdirSync(path);
      else unlinkSync(path);
    });
    this.untracked = false;
  }

  create(path: string) {
    mkdirSync(path, { mode: 0o700 });
    this.remember(path, true);
  }

  copy(source: string, destination: string) {
    if (!lstatSync(source).isDirectory()) throw new Error("expected a bundle directory");
    this.create(destination);
    for (const entry of readdirSync(source, { withFileTypes: true })) {
      const src = join(source, entry.name);
      const dst = join(destination, entry.name);
      if (entry.isDirectory()) this.copy(src, dst);
      else if (entry.isFile()) {
        copyFileSync(src, dst, constants.COPYFILE_EXCL);
        this.remember(dst, false);
      } else throw new Error("unsupported bundle entry");
    }
  }

  restore() {
    if (this.untracked) throw new Error("placement not recorded");
    for (const check of this.checks) check();
    for (const remove of this.undo.reverse()) remove();
  }
}

const consumed = new WeakSet<StarterSession>();

export function runStarter(scenario: Scenario, session?: StarterSession) {
  if (!session || consumed.has(session) || !Object.hasOwn(scenarios, scenario)) {
    throw new Error("BLOCKED: no qualified Starter session");
  }
  consumed.add(session);
  const steps = scenarios[scenario];
  const protocol = scenario === "e2e" ? join(session.scratch, "protocol") : undefined;
  const operations: Operation[] = ["deploy", ...steps, "stop", "restore"];
  if (protocol) operations.push("protocol-files");
  for (const operation of operations) {
    if (session.authorize(scenario, operation) !== "authorized") {
      throw new Error(`BLOCKED: ${operation}`);
    }
  }
  if (session.verifyTarget() !== "owned") throw new Error("BLOCKED: unknown target");

  const placement = new Placement();
  let launchAttempted = false;
  try {
    if (protocol) placement.create(protocol);
    placement.copy(session.bundle, join(session.plugins, basename(session.bundle)));
    for (const step of steps) {
      if (session.verifyTarget() !== "owned") throw new Error("target changed");
      if (step === "launch") launchAttempted = true;
      if (session.perform(step, protocol) !== "confirmed") throw new Error(`unconfirmed: ${step}`);
    }
  } finally {
    try {
      if (launchAttempted && session.stop() !== "recovered") throw new Error("stop unconfirmed");
      placement.restore();
    } catch {
      const reason = "CLEANUP_PENDING: Starter session or placement not recovered";
      session.quarantine(reason);
      throw new Error(reason);
    }
  }
}

if (import.meta.main) {
  // No production adapter until the public upstream route is qualified.
  try {
    const mode = process.argv[2];
    if (mode !== "normal" && mode !== "e2e") throw new Error("Expected normal or e2e");
    runStarter(mode);
  } catch (error) {
    console.error(error instanceof Error ? error.message : "Starter acceptance failed");
    process.exitCode = 2;
  }
}
