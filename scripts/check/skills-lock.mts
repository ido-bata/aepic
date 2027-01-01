// Verifies skills-lock.json against the installed skills and the .gitignore
// contract that makes them restorable.
//
// Installed external skills are git-ignored: the lock plus `.gitignore` are the
// committed state, and `bunx skills install --frozen-lockfile` restores the
// files. A fresh clone therefore has no `.agents/skills/` entries until that
// command runs, which is a supported state rather than an error.
//
// Verified here:
//   - lock version 2 (skills CLI >= 1.9) with a pinned ref, source and hash
//   - the folder hash of every installed skill matches `computedHash`
//   - a skill that is not installed is covered by `.gitignore`
//   - an installed skill missing from the lock is drift
// Upstream freshness is not verified; `bunx skills check` reports that.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, realpathSync, statSync } from "node:fs";
import { join, resolve, sep } from "node:path";

const root = resolve(new URL("../..", import.meta.url).pathname);
const skillsDir = join(root, ".agents", "skills");

interface LockEntry {
  source?: string;
  ref?: string;
  sourceType?: string;
  skillPath?: string;
  computedHash?: string;
}

// skills-lock.json version 2 (skills CLI >= 1.9): mirrors the CLI's
// hashSkillFiles — excludes metadata.json and tool caches, frames each file as
// `path NUL length NUL content`, sorts paths byte-wise, normalizes CRLF in text
// files and leaves binary files (any NUL byte) untouched.
const EXCLUDED_FILES = new Set(["metadata.json"]);
const EXCLUDED_DIRS = new Set([".git", "__pycache__", "__pypackages__"]);

interface HashedFile {
  path: string;
  content: Buffer;
}

function normalize(content: Buffer): Buffer {
  if (content.includes(0) || !content.includes("\r\n")) return content;
  return Buffer.from(content.toString("latin1").replaceAll("\r\n", "\n"), "latin1");
}

function collect(dir: string, prefix: string, skillRoot: string, out: HashedFile[]): void {
  for (const entry of readdirSync(join(dir, prefix), { withFileTypes: true })) {
    if (EXCLUDED_FILES.has(entry.name)) continue;
    if (entry.isDirectory() && EXCLUDED_DIRS.has(entry.name)) continue;
    const relative = prefix ? `${prefix}/${entry.name}` : entry.name;
    const full = join(dir, prefix, entry.name);
    if (entry.isDirectory()) {
      collect(dir, relative, skillRoot, out);
    } else if (entry.isSymbolicLink()) {
      try {
        const target = realpathSync(full);
        if (target !== skillRoot && !target.startsWith(skillRoot + sep)) continue;
        if (statSync(target).isFile()) out.push({ path: relative, content: normalize(readFileSync(target)) });
      } catch {
        /* dangling symlink: skip like the CLI */
      }
    } else if (entry.isFile()) {
      out.push({ path: relative, content: normalize(readFileSync(full)) });
    }
  }
}

function folderHash(directory: string): string {
  const files: HashedFile[] = [];
  collect(directory, "", realpathSync(directory), files);
  files.sort((a, b) => Buffer.compare(Buffer.from(a.path, "utf8"), Buffer.from(b.path, "utf8")));
  const sha = createHash("sha256");
  for (const file of files) {
    sha.update(Buffer.from(file.path, "utf8"));
    sha.update("\0");
    sha.update(String(file.content.length));
    sha.update("\0");
    sha.update(file.content);
  }
  return sha.digest("hex");
}

function isIgnored(relativePath: string): boolean {
  const result = spawnSync("git", ["check-ignore", "-q", "--", relativePath], {
    cwd: root,
    stdio: "ignore",
  });
  return result.status === 0;
}

const errors: string[] = [];
const lock = JSON.parse(readFileSync(join(root, "skills-lock.json"), "utf8")) as {
  version?: number;
  skills?: Record<string, LockEntry>;
};

if (lock.version !== 2) errors.push(`unexpected lock version: ${lock.version} (expected 2)`);
const skills = lock.skills ?? {};
const names = Object.keys(skills).sort();
if (names.length === 0) errors.push("skills-lock.json contains no skills");

let installed = 0;
let restorable = 0;
for (const name of names) {
  const entry = skills[name];
  for (const field of ["source", "computedHash", "ref"] as const) {
    if (!entry[field]) errors.push(`${name}: missing ${field} (unpinned or incomplete lock entry)`);
  }
  const relative = `.agents/skills/${name}`;
  const skillFile = join(root, relative, "SKILL.md");
  if (!existsSync(skillFile)) {
    if (isIgnored(`${relative}/SKILL.md`)) {
      restorable += 1;
    } else {
      errors.push(
        `${name}: not installed and not covered by .gitignore ` +
          "(run 'bunx skills install --frozen-lockfile' or re-add it with --gitignore)",
      );
    }
    continue;
  }
  installed += 1;
  const actual = folderHash(join(root, relative));
  if (entry.computedHash && actual !== entry.computedHash) {
    errors.push(
      `${name}: installed files differ from computedHash ` +
        "(do not edit installed skills; run 'bunx skills install --force' or 'bunx skills update')",
    );
  }
}

if (existsSync(skillsDir)) {
  for (const dir of readdirSync(skillsDir)) {
    if (!skills[dir]) errors.push(`.agents/skills/${dir}: installed but not in skills-lock.json`);
  }
}

if (errors.length > 0) {
  console.error("skills-lock check FAILED:");
  for (const error of errors) console.error(`  - ${error}`);
  process.exit(1);
}

console.log(
  `skills-lock check OK: ${names.length} skills pinned ` +
    `(${installed} installed and hash-verified, ${restorable} restorable from the lock)`,
);
