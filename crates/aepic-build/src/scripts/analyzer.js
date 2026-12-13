// aepic-build signature analyzer: extracts exported function signatures
// from a TypeScript entry file using the project's own `typescript`
// install. Prints a JSON array to stdout:
//   [{"name":"getAeEnv","params":[{"name":"x","type":"string"}],"returns":"..."}]
// Run with cwd = project root so `require('typescript')` resolves.
const ts = require('typescript');
const path = require('path');

const entries = process.argv.slice(2).map((p) => path.resolve(p));
const program = ts.createProgram(entries, {
  target: ts.ScriptTarget.ES2015,
  module: ts.ModuleKind.CommonJS,
  strict: true,
  skipLibCheck: true,
  types: [],
});
const checker = program.getTypeChecker();
const sources = entries
  .map((e) => program.getSourceFile(e))
  .filter(Boolean);
if (sources.length !== entries.length) {
  console.error('analyzer: entry not in program');
  process.exit(2);
}

const out = [];
for (const source of sources) {
  ts.forEachChild(source, (node) => {
  const isExported =
    (ts.getCombinedModifierFlags(node) & ts.ModifierFlags.Export) !== 0;
  if (!isExported || !ts.isFunctionDeclaration(node) || !node.name) return;
  const sig = checker.getSignatureFromDeclaration(node);
  if (!sig) return;
  const params = sig.parameters.map((p) => ({
    name: p.name,
    type: checker.typeToString(checker.getTypeOfSymbolAtLocation(p, node), node, ts.TypeFormatFlags.NoTruncation | ts.TypeFormatFlags.InTypeAlias),
  }));
  const ret = checker.getReturnTypeOfSignature(sig);
  out.push({
    name: node.name.text,
    params,
    returns: checker.typeToString(ret, node, ts.TypeFormatFlags.NoTruncation | ts.TypeFormatFlags.InTypeAlias),
  });
  });
}
process.stdout.write(JSON.stringify(out));
