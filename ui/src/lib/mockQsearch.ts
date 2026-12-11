// The stub's copy of the backend's power search (crates/engine/src/qsearch.rs):
// words, OR / |, NOT / -word, brackets, "phrases", * and ?, and the fields
// name: folder: ext: opened: saved: size:. Only for the stub and the screen
// suites; the real search is in the program.

export interface QRow {
  path: string;
  name: string;
  folder: string;
  ext: string;
  when: number | null;
  size: number | null;
}
export interface QOptions {
  now: number;
  tz: number;
  sizeOk: boolean;
}
export interface QResult {
  hint: string | null;
  matches: (r: QRow) => boolean;
}

export const fold = (s: string): string => s.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
const DAY = 86_400_000;

type Test = (r: QRow) => boolean;
const glob = (text: string, wild: boolean, anchored: boolean): ((s: string) => boolean) => {
  const body = [...fold(text)].map((c) => (wild && c === "*" ? ".*" : wild && c === "?" ? "." : c.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))).join("");
  const re = new RegExp(anchored ? `^${body}$` : body, "s");
  return (s) => re.test(s);
};

function range(op: string, lo: number, hi: number, rel: boolean): [number, number] {
  const inf = Infinity;
  if (rel) return op === "<" ? [-inf, lo] : op === "<=" ? [-inf, lo + 1] : op === ">" ? [lo + 1, inf] : [lo, inf];
  return op === ">" ? [hi, inf] : op === ">=" ? [lo, inf] : op === "<" ? [-inf, lo] : op === "<=" ? [-inf, hi] : [lo, hi];
}

function fieldTest(name: string, value: string, quoted: boolean, o: QOptions): Test {
  const text = (pick: (r: QRow) => string): Test => {
    if (!value) return () => true;
    const g = glob(value, !quoted, false);
    return (r) => g(pick(r));
  };
  if (name === "name") return text((r) => r.name);
  if (name === "folder") return text((r) => r.folder);
  if (name === "ext") {
    const gs = value.split(",").map((p) => p.trim().replace(/^\.+/, "")).filter(Boolean).map((p) => glob(p, !quoted, true));
    return gs.length ? (r) => gs.some((g) => g(r.ext)) : () => true;
  }
  const op = (/^(>=|<=|>|<|=)/.exec(value)?.[1] ?? "");
  const rest = value.slice(op.length);
  if (name === "opened" || name === "saved") {
    if (!value) return () => true;
    let g: [number, number];
    const rel = /^(\d{1,4})([dwm])$/i.exec(rest);
    if (rel) {
      const p = o.now - Number(rel[1]) * { d: 1, w: 7, m: 30 }[rel[2]!.toLowerCase() as "d"] * DAY;
      g = range(op, p, p + 1, true);
    } else {
      const iso = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(rest);
      const us = /^(\d{1,2})\/(\d{1,2})\/(\d{4})$/.exec(rest);
      const [y, m, d] = iso ? [+iso[1]!, +iso[2]!, +iso[3]!] : us ? [+us[3]!, +us[1]!, +us[2]!] : [0, 0, 0];
      const t = Date.UTC(y, m - 1, d);
      if (!y || m < 1 || m > 12 || d < 1 || new Date(t).getUTCDate() !== d) throw new Error(`Not a date: "${value.slice(0, 40)}"`);
      const s = t - o.tz * 60_000;
      g = range(op, s, s + DAY, false);
    }
    return (r) => r.when !== null && r.when >= g[0] && r.when < g[1];
  }
  if (name === "size") {
    if (!o.sizeOk) throw new Error("size: works in Recovery files");
    if (!value) return () => true;
    const m = /^(\d+(?:\.\d+)?)(b|kb|mb|gb)?$/i.exec(rest);
    if (!m) throw new Error(`Not a size: "${value.slice(0, 40)}"`);
    const n = Math.round(Number(m[1]) * ({ b: 1, kb: 1024, mb: 1048576, gb: 1073741824 }[(m[2] ?? "b").toLowerCase() as "b"]));
    const g = op === ">" ? [n + 1, Infinity] : op === ">=" ? [n, Infinity] : op === "<" ? [-Infinity, n] : op === "<=" ? [-Infinity, n + 1] : [n, n + 1];
    return (r) => r.size !== null && r.size >= g[0]! && r.size < g[1]!;
  }
  throw new Error(`Unknown field "${name.slice(0, 40)}:"`);
}

type Tok = { k: "(" | ")" | "|" } | { k: "w"; w: string } | { k: "p"; neg: boolean; field: string | null; t: string };

function tokens(text: string): Tok[] {
  const out: Tok[] = [];
  let cur = "";
  const flush = () => {
    if (cur) out.push({ k: "w", w: cur });
    cur = "";
  };
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (c === "(" || c === ")" || c === "|") {
      flush();
      out.push({ k: c });
    } else if (c === '"') {
      const j = text.indexOf('"', i + 1);
      if (j < 0) throw new Error("Unclosed quote");
      const m = /^(-?)(?:([A-Za-z]{2,}):)?$/.exec(cur);
      if (m) {
        out.push({ k: "p", neg: !!m[1], field: m[2]?.toLowerCase() ?? null, t: text.slice(i + 1, j) });
        cur = "";
      } else {
        flush();
        out.push({ k: "p", neg: false, field: null, t: text.slice(i + 1, j) });
      }
      i = j;
    } else if (/\s/.test(c)) flush();
    else cur += c;
  }
  flush();
  return out;
}

function build(text: string, o: QOptions): Test {
  const toks = tokens(text);
  let at = 0;
  let terms = 0;
  const isW = (t: Tok | undefined, w: string) => t?.k === "w" && t.w === w;
  const isOr = (t: Tok | undefined) => t?.k === "|" || isW(t, "OR");
  const unary = (depth: number): Test => {
    let neg = false;
    while (isW(toks[at], "NOT")) {
      at++;
      neg = !neg;
    }
    const t = toks[at];
    let n: Test;
    if (!t) throw new Error("Missing a term at the end");
    if (t.k === ")") throw new Error("Missing a term before )");
    if (isOr(t) || isW(t, "AND")) throw new Error("Missing a term before OR/AND");
    if (t.k === "(") {
      if (depth >= 5) throw new Error("Too many brackets inside brackets");
      at++;
      n = or(depth + 1);
      if (toks[at]?.k !== ")") throw new Error("Missing )");
      at++;
    } else {
      if (++terms > 20) throw new Error("Too many terms (most 20)");
      at++;
      if (t.k === "p") {
        if (t.neg) neg = !neg;
        n = t.field ? fieldTest(t.field, t.t, true, o) : ((g) => (r: QRow) => g(r.path))(glob(t.t, false, false));
      } else {
        if (t.k !== "w") throw new Error("Missing a term before OR/AND");
        let w = t.w;
        if (w.startsWith("-") && w.length > 1) {
          neg = !neg;
          w = w.slice(1);
        }
        const f = /^([A-Za-z]{2,}):(.*)$/s.exec(w);
        n = f ? fieldTest(f[1]!.toLowerCase(), f[2]!, false, o) : ((g) => (r: QRow) => g(r.path))(glob(w, true, false));
      }
    }
    const inner = n;
    return neg ? (r) => !inner(r) : inner;
  };
  const and = (depth: number): Test => {
    const parts = [unary(depth)];
    for (;;) {
      const t = toks[at];
      if (!t || t.k === ")" || isOr(t)) break;
      if (isW(t, "AND")) at++;
      parts.push(unary(depth));
    }
    return (r) => parts.every((p) => p(r));
  };
  const or = (depth: number): Test => {
    const parts = [and(depth)];
    while (isOr(toks[at])) {
      at++;
      parts.push(and(depth));
    }
    return (r) => parts.some((p) => p(r));
  };
  const n = or(0);
  if (at < toks.length) throw new Error("Unexpected )");
  return n;
}

export function qsearch(text: string, o: QOptions): QResult {
  const t = text.slice(0, 500);
  if (!t.trim()) return { hint: null, matches: () => true };
  try {
    return { hint: null, matches: build(t, o) };
  } catch (e) {
    const gs = t.split(/\s+/).filter(Boolean).map((w) => glob(w, false, false));
    return { hint: `${(e as Error).message}, searching as plain words`, matches: (r) => gs.every((g) => g(r.path)) };
  }
}
