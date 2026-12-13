// oxlint-disable no-var -- ExtendScript is ES3; `var` is required.
// Typed ExtendScript helpers — the "TS 補完" route (route C).
//
// Rules (see AGENTS.md): prefer AEGP (`aepic_core`) for anything it can
// express; use this file only for ExtendScript-only capabilities
// (e.g. `app.project.renderQueue`, undocumented DOM corners). Every
// export must have JSON-serializable inputs and outputs — the bridge
// marshals through `JSON.stringify`/`serde_json`.
//
// IMPORTANT: ExtendScript is ES3. Write ES5-style TypeScript here —
// `var`, `function`, no arrow functions, `const`/`let`, classes, or
// template literals. Files under `scripts/` share one global scope:
// `import` lines are stripped and `export function`/`export var`
// become callable `__aepic.<name>` bridge functions. `export {}` and
// `export default` are not supported.

/** AE application version string, e.g. "27.0". */
export function aeVersion(): string {
  return String(app.version);
}

/** Active project name, or null when no project is open. */
export function projectName(): string | null {
  var project = app.project;
  if (!project) return null;
  return String(project.file ? project.file.name : "untitled");
}

/** Number of items in the project. */
export function itemCount(): number {
  return app.project.numItems;
}

/** Opens a new project when none is open; returns true if one was created. */
export function ensureProject(): boolean {
  var had = !!app.project;
  if (!had) app.newProject();
  return !had;
}

/** Creates a comp and opens it in a viewer (opening a project first if needed). */
export function newComp(
  name: string,
  width: number,
  height: number,
  duration: number
): boolean {
  ensureProject();
  var comp = app.project.items.addComp(name, width, height, 1.0, duration, 30);
  if (!comp) return false;
  comp.openInViewer();
  return true;
}
