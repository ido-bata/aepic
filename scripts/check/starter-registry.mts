import { cpSync, existsSync, linkSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";

interface Crate {
  name: string;
  version: string;
  source?: string;
  checksum?: string;
}

function indexPath(name: string): string {
  switch (name.length) {
    case 1:
    case 2:
      return `${name.length}/${name}`;
    case 3:
      return `3/${name[0]}/${name}`;
    default:
      return `${name.slice(0, 2)}/${name.slice(2, 4)}/${name}`;
  }
}

const [packaged, destination] = process.argv.slice(2);
if (!packaged || !destination) {
  throw new Error("Usage: bun scripts/check/starter-registry.mts <cargo tmp-registry> <new registry directory>");
}

const registry = resolve(destination);
const cargoRegistry = join(process.env.CARGO_HOME ?? join(homedir(), ".cargo"), "registry");
const source = "registry+https://github.com/rust-lang/crates.io-index";
const indexes = readdirSync(join(cargoRegistry, "index")).filter((name) => name.startsWith("index.crates.io-"));
const lock = Bun.TOML.parse(readFileSync("Cargo.lock", "utf8")) as { package: Crate[] };

// Use Cargo's own publish-shaped metadata for the workspace packages.
mkdirSync(registry);
cpSync(join(packaged, "index"), join(registry, "index"), { recursive: true });
for (const file of readdirSync(packaged).filter((name) => name.endsWith(".crate"))) {
  linkSync(join(packaged, file), join(registry, file));
}

const entries = new Map<string, string[]>();
for (const crate of lock.package) {
  if (!crate.source) continue;
  if (crate.source !== source || !crate.checksum) {
    throw new Error(`Unsupported dependency source: ${crate.name} ${crate.source}`);
  }
  const file = `${crate.name}-${crate.version}.crate`;
  const path = indexPath(crate.name.toLowerCase());
  let found = false;
  for (const index of indexes) {
    const cached = join(cargoRegistry, "index", index, ".cache", path);
    const archive = join(cargoRegistry, "cache", index, file);
    if (!existsSync(cached) || !existsSync(archive)) continue;
    // Sparse index caches frame each original JSON row with NUL bytes.
    const entry = readFileSync(cached, "utf8").split("\0").find((row) => {
      if (!row.startsWith("{")) return false;
      const value = JSON.parse(row);
      return value.name === crate.name && value.vers === crate.version && value.cksum === crate.checksum;
    });
    if (!entry) continue;
    const rows = entries.get(path) ?? [];
    rows.push(entry);
    entries.set(path, rows);
    linkSync(archive, join(registry, file));
    found = true;
    break;
  }
  if (!found) throw new Error(`Missing locked registry dependency: ${file}; run cargo fetch --locked`);
}

for (const [path, rows] of entries) {
  const file = join(registry, "index", path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${rows.join("\n")}\n`, { flag: "ax" });
}
