// Verifies skills-lock.json structural integrity and that every locked skill
// is actually vendored under .agents/skills/. Does not recompute upstream
// hashes; `bunx skills install --frozen-lockfile` is the restore path and CI
// runs it for network-backed verification.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = new URL("../..", import.meta.url).pathname;
const lockPath = join(root, "skills-lock.json");
const skillsDir = join(root, ".agents", "skills");

interface LockEntry {
  source: string;
  ref?: string;
  sourceType?: string;
  skillPath?: string;
  computedHash?: string;
  installMode?: string;
}

const lock = JSON.parse(readFileSync(lockPath, "utf8"));
const skills = lock.skills as Record<string, LockEntry>;

const errors: string[] = [];
if (lock.version !== 2) errors.push(`unexpected lock version: ${lock.version}`);

const names = Object.keys(skills).sort();
if (names.length === 0) errors.push("skills-lock.json contains no skills");

for (const name of names) {
  const entry = skills[name];
  for (const field of ["source", "computedHash"] as const) {
    if (!entry[field]) errors.push(`${name}: missing ${field}`);
  }
  if (!entry.ref) errors.push(`${name}: missing ref (unpinned install)`);
  const skillFile = join(skillsDir, name, "SKILL.md");
  if (!existsSync(skillFile)) {
    errors.push(`${name}: locked but .agents/skills/${name}/SKILL.md missing`);
  }
}

// Orphaned vendored skills not present in the lock.
if (existsSync(skillsDir)) {
  const { readdirSync } = await import("node:fs");
  for (const dir of readdirSync(skillsDir)) {
    if (!skills[dir]) errors.push(`.agents/skills/${dir}: vendored but not in skills-lock.json`);
  }
}

if (errors.length > 0) {
  console.error("skills-lock check FAILED:");
  for (const e of errors) console.error(`  - ${e}`);
  process.exit(1);
}
console.log(`skills-lock check OK: ${names.length} skills pinned and vendored`);
