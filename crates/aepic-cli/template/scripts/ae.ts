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
// become callable `_aepic.<name>` bridge functions. `export {}` and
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

/**
 * E2E session guard: refuses to run against a project that already has
 * content so `aepic test --e2e` never modifies a user's project. An
 * absent project is replaced by a fresh untitled one; an open project
 * must have zero items.
 */
export function sessionBegin(): boolean {
  var project = app.project;
  if (project && project.numItems > 0) {
    throw new Error(
      "unsafe e2e session: project has " +
        project.numItems +
        " item(s); close it before running `aepic test --e2e`"
    );
  }
  if (!project) {
    app.newProject();
    project = app.project;
  }
  return true;
}

/**
 * E2E session cleanup: closes the active project without saving. Safe
 * because `sessionBegin` guarantees every item in it was created by the
 * test; for a previously saved project this discards only the unsaved
 * test additions.
 */
export function sessionEnd(): boolean {
  var project = app.project;
  if (!project) return false;
  project.close(CloseOptions.DO_NOT_SAVE_CHANGES);
  return true;
}

/**
 * Independent AE-side observation via the ExtendScript DOM (not the
 * AEGP route the plugin uses): project item and comp counts.
 */
export function aeCounts(): { items: number; comps: number } {
  var counts = { items: 0, comps: 0 };
  var project = app.project;
  if (!project) return counts;
  counts.items = project.numItems;
  for (var i = 1; i <= project.numItems; i++) {
    if (project.items[i] instanceof CompItem) counts.comps++;
  }
  return counts;
}

/** Layer count of the active comp, or -1 when no comp is active. */
export function compLayerCount(): number {
  var item = app.project ? app.project.activeItem : null;
  if (!item || !(item instanceof CompItem)) return -1;
  return item.layers.length;
}

/** `;`-joined layer names of the active comp, or "" when none is active. */
export function compLayerNames(): string {
  var item = app.project ? app.project.activeItem : null;
  if (!item || !(item instanceof CompItem)) return "";
  var names = [];
  for (var i = 1; i <= item.layers.length; i++) {
    names.push(String(item.layers[i].name));
  }
  return names.join(";");
}

/**
 * Active item's name and type, or null when no project/item is active.
 * The ExtendScript-DOM counterpart to the AEGP comp the panel tracks —
 * e2e correlates the two because they can diverge (MRU comp vs active
 * item, multi-project sessions).
 */
export function activeItemInfo(): { name: string; type: string } | null {
  var project = app.project;
  if (!project) return null;
  var item = project.activeItem;
  if (!item) return null;
  var type = "unknown";
  if (item instanceof CompItem) type = "comp";
  else if (item instanceof FootageItem) type = "footage";
  else if (item instanceof FolderItem) type = "folder";
  return { name: String(item.name), type: type };
}

/**
 * Active comp summary, or null when no comp is active. Exercises the
 * bridge's nested-object + nullable return path.
 */
export function compInfo(): {
  name: string;
  width: number;
  height: number;
  duration: number;
  frameRate: number;
  layerCount: number;
} | null {
  var item = app.project ? app.project.activeItem : null;
  if (!item || !(item instanceof CompItem)) return null;
  return {
    name: String(item.name),
    width: item.width,
    height: item.height,
    duration: item.duration,
    frameRate: item.frameRate,
    layerCount: item.layers.length
  };
}

/**
 * `name=label;...` for every layer of the active comp (top to bottom),
 * or "" when no comp is active. Independent ExtendScript-DOM readback of
 * the label slots the panel writes through AEGP — used by e2e to verify
 * `AEGP_SetLayerLabel` results on a different API surface.
 */
export function layerLabels(): string {
  var item = app.project ? app.project.activeItem : null;
  if (!item || !(item instanceof CompItem)) return "";
  var parts = [];
  for (var i = 1; i <= item.layers.length; i++) {
    parts.push(String(item.layers[i].name) + "=" + String(item.layers[i].label));
  }
  return parts.join(";");
}

/**
 * `;`-joined names of layers in the active comp whose name appears in
 * `names`. Exercises the array-parameter path.
 */
export function layersByName(names: string[]): string {
  var item = app.project ? app.project.activeItem : null;
  if (!item || !(item instanceof CompItem)) return "";
  var found = [];
  for (var i = 1; i <= item.layers.length; i++) {
    var layerName = String(item.layers[i].name);
    for (var j = 0; j < names.length; j++) {
      if (names[j] === layerName) {
        found.push(layerName);
        break;
      }
    }
  }
  return found.join(";");
}
