// aepic-build signature analyzer: extracts exported function signatures
// from TypeScript sources using the project's own `typescript` install.
// Prints a JSON array to stdout:
//   [{"name":"fn","params":[{"name":"x","type":{...}}],"returns":{...}}]
//
// Types are emitted as structured descriptors, not strings:
//   {"kind":"string"|"number"|"boolean"|"void"|"any"|"null"}
//   {"kind":"array","of":T}
//   {"kind":"nullable","of":T}
//   {"kind":"object","name":"Foo"|null,"fields":[{"name":"x","type":T,"optional":bool}]}
//   {"kind":"dict","of":T}
// Run with cwd = project root so `require('typescript')` resolves.
const ts = require('typescript');
const path = require('path');

const entries = process.argv.slice(2).map((p) => path.resolve(p));

// Load the project's tsconfig so inferred types resolve against the
// same lib and AE DOM declarations `tsc --noEmit` checked; without it
// signatures touching `app`/`CompItem` degrade to `any`.
let options = {
  target: ts.ScriptTarget.ES2015,
  module: ts.ModuleKind.CommonJS,
  strict: true,
  skipLibCheck: true,
  types: [],
};
let rootNames = entries;
const cfgPath = ts.findConfigFile(process.cwd(), ts.sys.fileExists, 'tsconfig.json');
if (cfgPath) {
  const cfg = ts.readConfigFile(cfgPath, ts.sys.readFile);
  if (cfg.config) {
    const parsed = ts.parseJsonConfigFileContent(
      cfg.config,
      ts.sys,
      path.dirname(cfgPath)
    );
    if (parsed.errors.length === 0) {
      options = { ...options, ...parsed.options, types: [] };
      rootNames = [...new Set([...entries, ...parsed.fileNames])];
    }
  }
}
const program = ts.createProgram(rootNames, options);
const checker = program.getTypeChecker();
const sources = entries
  .map((e) => program.getSourceFile(e))
  .filter(Boolean);
if (sources.length !== entries.length) {
  console.error('analyzer: entry not in program');
  process.exit(2);
}
const entrySet = new Set(entries);

function fail(msg) {
  console.error('analyzer: ' + msg);
  process.exit(1);
}

// Is `t` declared in one of the script entry files (vs a lib .d.ts type
// like Date or an AE DOM class)? Only project-declared object shapes are
// safe to turn into serde structs.
function isLocalType(t) {
  const sym = t.aliasSymbol || t.symbol;
  if (!sym || !sym.declarations || sym.declarations.length === 0) {
    return true; // anonymous object literal
  }
  return sym.declarations.some((d) => {
    const sf = d.getSourceFile();
    return sf && entrySet.has(path.resolve(sf.fileName));
  });
}

function literalKind(t) {
  if (t.isStringLiteral && t.isStringLiteral()) return 'string';
  if (t.isNumberLiteral && t.isNumberLiteral()) return 'number';
  if (t.isBooleanLiteral && t.isBooleanLiteral()) return 'boolean';
  return null;
}

function typeDesc(t, ctx) {
  const flags = t.flags;
  if (flags & ts.TypeFlags.Any) return { kind: 'any' };
  if (flags & ts.TypeFlags.String || flags & ts.TypeFlags.StringLiteral) {
    return { kind: 'string' };
  }
  if (flags & ts.TypeFlags.Number || flags & ts.TypeFlags.NumberLiteral) {
    return { kind: 'number' };
  }
  if (flags & ts.TypeFlags.Boolean || flags & ts.TypeFlags.BooleanLiteral) {
    return { kind: 'boolean' };
  }
  if (flags & ts.TypeFlags.Void || flags & ts.TypeFlags.Undefined) {
    return { kind: 'void' };
  }
  if (flags & ts.TypeFlags.Null) return { kind: 'null' };
  if (flags & ts.TypeFlags.Never || flags & ts.TypeFlags.Unknown) {
    fail(`unsupported type '${checker.typeToString(t)}' in ${ctx}`);
  }
  if (t.isUnion && t.isUnion()) {
    const members = t.types;
    const nonNull = members.filter(
      (m) =>
        !(m.flags & ts.TypeFlags.Null) && !(m.flags & ts.TypeFlags.Undefined)
    );
    if (nonNull.length === 1 && nonNull.length !== members.length) {
      return { kind: 'nullable', of: typeDesc(nonNull[0], ctx) };
    }
    // Union of literals of one base kind collapses to that kind.
    const kinds = new Set(nonNull.map((m) => literalKind(m)).filter(Boolean));
    if (kinds.size === 1 && nonNull.length === members.length) {
      return { kind: [...kinds][0] };
    }
    fail(`unsupported union type '${checker.typeToString(t)}' in ${ctx}`);
  }
  if (checker.isArrayType(t) || checker.isTupleType(t)) {
    if (checker.isTupleType(t)) {
      fail(`tuple type '${checker.typeToString(t)}' is not supported in ${ctx}`);
    }
    const args = checker.getTypeArguments(t);
    const elem = args && args.length ? args[0] : null;
    if (!elem) fail(`cannot resolve array element type in ${ctx}`);
    return { kind: 'array', of: typeDesc(elem, ctx + '[]') };
  }
  if (flags & ts.TypeFlags.Object) {
    if (t.getCallSignatures().length > 0) {
      fail(`function type '${checker.typeToString(t)}' is not supported in ${ctx}`);
    }
    const indexInfos = checker.getIndexInfosOfType
      ? checker.getIndexInfosOfType(t)
      : [];
    const strIndex = indexInfos.find((i) => i.keyType.flags & ts.TypeFlags.String);
    if (strIndex) {
      return { kind: 'dict', of: typeDesc(strIndex.type, ctx + '{}') };
    }
    if (indexInfos.length > 0) {
      fail(
        `unsupported index signature in '${checker.typeToString(t)}' in ${ctx} — ` +
          'only string-keyed records (Record<string, T>) are supported'
      );
    }
    if (!isLocalType(t)) {
      fail(
        `non-JSON object type '${checker.typeToString(t)}' in ${ctx} — ` +
          'only plain objects declared in scripts/ are supported'
      );
    }
    const props = checker.getPropertiesOfType(t).map((sym) => {
      const decl = sym.valueDeclaration || sym.declarations?.[0];
      const optional =
        (sym.flags & ts.SymbolFlags.Optional) !== 0 ||
        (decl && ts.isPropertySignature(decl) && decl.questionToken !== undefined);
      const loc =
        decl ||
        (t.aliasSymbol && t.aliasSymbol.declarations && t.aliasSymbol.declarations[0]) ||
        (t.symbol && t.symbol.declarations && t.symbol.declarations[0]);
      const pt = loc
        ? checker.getTypeOfSymbolAtLocation(sym, loc)
        : checker.getDeclaredTypeOfSymbol(sym);
      return {
        name: sym.name,
        optional: !!optional,
        type: typeDesc(pt, `${ctx}.${sym.name}`),
      };
    });
    // Sort fields for deterministic output regardless of checker order.
    props.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    const sym = t.aliasSymbol || t.symbol;
    const name = sym && sym.name && sym.name !== '__type' ? sym.name : null;
    return { kind: 'object', name, fields: props };
  }
  fail(`unsupported type '${checker.typeToString(t)}' (${flags}) in ${ctx}`);
}

const out = [];
// Emits one signature descriptor for a callable node (function
// declaration or function/arrow expression bound by `export var`).
function emit(name, node) {
  const sig = checker.getSignatureFromDeclaration(node);
  if (!sig) return;
  const params = sig.parameters.map((p, i) => {
    // `p.name` is the parameter's symbol name: an identifier string for
    // plain params, a generated binding name (`__0`) for destructured
    // patterns — only identifier-shaped names are kept, anything else
    // falls back to a positional name.
    const raw = typeof p.name === "string" ? p.name : undefined;
    const pname =
      raw && /^[A-Za-z_$][\w$]*$/.test(raw) && !raw.startsWith("__")
        ? raw
        : `arg${i}`;
    const pt = checker.getTypeOfSymbolAtLocation(p, node);
    return {
      name: pname,
      type: typeDesc(pt, `${name}(${pname})`),
    };
  });
  const ret = checker.getReturnTypeOfSignature(sig);
  out.push({
    name,
    params,
    returns: typeDesc(ret, `${name}()`),
  });
}

for (const source of sources) {
  ts.forEachChild(source, (node) => {
    const isExported =
      (ts.getCombinedModifierFlags(node) & ts.ModifierFlags.Export) !== 0;
    if (!isExported) return;
    if (ts.isFunctionDeclaration(node) && node.name) {
      emit(node.name.text, node);
      return;
    }
    // `export var f = function(...) {}` / `export var f = (...) => ...`
    // bind a callable under the export name; without this they became
    // bundle globals with no `_aepic` bridge and no Rust stub.
    if (ts.isVariableStatement(node)) {
      for (const decl of node.declarationList.declarations) {
        // Only plain names carry `.text`; destructured binding
        // patterns do not and cannot name a bridge export.
        if (typeof decl.name.text !== "string" || !decl.initializer) {
          continue;
        }
        const init = decl.initializer;
        if (ts.isFunctionExpression(init) || ts.isArrowFunction(init)) {
          emit(decl.name.text, init);
        }
      }
    }
  });
}
process.stdout.write(JSON.stringify(out));
