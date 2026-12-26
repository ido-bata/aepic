# scripts/

Typed ExtendScript sources for the route-C bridge. `aepic.toml`'s
`[scripts].entry` names the anchor file; every `*.ts` in this directory
is transpiled and concatenated into one ExtendScript global scope.

Constraints (ExtendScript is ES3):

- ES5-style TypeScript only: `var`, `function`, no arrow functions,
  `const`/`let`, classes, or template literals.
- No module graph: `import` lines are stripped. Declare shared helpers
  once and call them across files.
- Exports: `export function` / `export var` only. `export {}` and
  `export default` are rejected by the pipeline.
- Every export must take and return JSON-serializable values.
