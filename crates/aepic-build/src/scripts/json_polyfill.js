// JSON polyfill for ExtendScript engines without a native JSON object.
// Guarded: skipped entirely when JSON already exists.
// oxlint-disable no-var -- ES3 target requires `var`; this file is
// concatenated verbatim into the ExtendScript bundle.
if (typeof JSON === "undefined") {
  JSON = (function () {
    function quote(s) {
      return '"' + String(s).replace(/([\\"\x00-\x1f])/g, function (a, b) {
        return b === '"' || b === "\\" ? "\\" + b
          : b === "\b" ? "\\b" : b === "\f" ? "\\f"
          : b === "\n" ? "\\n" : b === "\r" ? "\\r"
          : b === "\t" ? "\\t"
          : "\\u" + ("000" + b.charCodeAt(0).toString(16)).slice(-4);
      }) + '"';
    }
    return {
      stringify: function (v) {
        var i, k, out;
        if (v === null || v === undefined) return "null";
        switch (typeof v) {
          case "number": return isFinite(v) ? String(v) : "null";
          case "boolean": return String(v);
          case "string": return quote(v);
        }
        if (v instanceof Array) {
          out = [];
          for (i = 0; i < v.length; i++) out.push(JSON.stringify(v[i]) || "null");
          return "[" + out.join(",") + "]";
        }
        if (typeof v === "object") {
          out = [];
          for (k in v) if (v.hasOwnProperty(k)) out.push(quote(k) + ":" + (JSON.stringify(v[k]) || "null"));
          return "{" + out.join(",") + "}";
        }
        return "null";
      },
      parse: function (s) {
        return eval("(" + s + ")");
      }
    };
  })();
}
