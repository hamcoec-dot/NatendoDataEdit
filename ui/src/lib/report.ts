// "Open as a new tab" on a report: what is asked of the app, the new tab's
// name, and the lines of the reports the screen holds whole.
import type { CheckSpec, DocInfo, DriftReport, FindSpec, Pattern, Profile, XrayReport } from "./backend";
import { binLabel } from "./profile";
import { cautions, findingText, percentText, type RelationsReport } from "./relations";

/** A report the screen holds: its lines and the tabs it was made from. */
export interface RowsAsk {
  kind: "rows";
  from: number[];
  columns: string[];
  rows: string[][];
  total: number;
}

export type ReportAsk =
  | RowsAsk
  | { kind: "folder"; dir: string; spec: { pattern: Pattern; subfolders: boolean; types: string[] } }
  | { kind: "find"; doc: number; searches: { doc: number; spec: FindSpec; header: boolean }[] }
  | { kind: "checks"; doc: number; spec: CheckSpec; rules: string[] }
  | { kind: "changes"; doc: number; header: boolean }
  | { kind: "since"; doc: number; checkpoint: number; header: boolean }
  | { kind: "patch"; doc: number }
  | { kind: "updates"; doc: number; header: boolean }
  | { kind: "match"; doc: number; other: number | null; spec: import("./match").MatchSpec };

export interface ReportTab {
  info: DocInfo;
  rows: number;
  total: number;
}

/** What the button reaches in the app. */
export interface ReportHost {
  /** Make the tab (not switched to); the words that say what was made. */
  open(what: string, ask: ReportAsk, source?: string): Promise<string>;
  stop(ask: ReportAsk): void;
}
export const REPORT_HOST = "reportTab";

/** "voters.csv" checked: "voters (problems)", then "voters (problems 2)". */
export function reportName(source: string, what: string, taken: readonly string[]): string {
  const base = source.replace(/\.[A-Za-z0-9]{1,8}$/, "");
  const used = new Set(taken.map((x) => x.toLowerCase()));
  for (let n = 1; ; n++) {
    const c = n === 1 ? `${base} (${what})` : `${base} (${what} ${n})`;
    if (!used.has(c.toLowerCase())) return c;
  }
}

const num = (n: number) => n.toLocaleString("en-US");

export function openedWords(r: ReportTab): string {
  const how = r.rows < r.total ? `the first ${num(r.rows)} of ${num(r.total)} lines` : `${num(r.rows)} ${r.rows === 1 ? "line" : "lines"}`;
  return `Opened as the new tab "${r.info.name}": ${how} (not saved yet: Ctrl+S).`;
}

const rowsAsk = (doc: number, columns: string[], rows: string[][], total = rows.length): RowsAsk => ({ kind: "rows", from: [doc], columns, rows, total });

export function contractRows(doc: number, r: DriftReport): RowsAsk {
  const rows: string[][] = [];
  const put = (area: string, column: string, finding: string, count: number | "" = "") => rows.push([area, column, finding, String(count)]);
  for (const x of r.renamed) put("Columns", x.from, x.by_alias ? `is ${x.to} (another title the contract accepts)` : `is probably ${x.to} (renamed)`);
  for (const t of r.missing) put("Columns", t, "missing");
  for (const t of r.added) put("Columns", t, "new");
  for (const t of r.moved) put("Columns", t, "moved");
  for (const c of r.columns) {
    if (c.type_misses) put("Types", c.title, "cells not of its type", c.type_misses);
    if (c.new_values) put("New values", c.title, `new values, such as ${c.first_new.join(", ")}`, c.new_values);
    if (c.blank_jump && c.baseline !== null) put("Blank cells", c.title, `${Math.round(c.blank_rate * 100)}% blank, was ${Math.round(c.baseline * 100)}%`, c.blanks);
  }
  for (const x of r.rules) if (x.failing) put("Checks", "", `rows break ${x.name}`, x.failing);
  for (const t of r.table) if (t.ok === false) put("Checks", "", `${t.name}: ${t.actual} (wants ${t.expected})`);
  for (const x of r.not_run) put("Checks", "", `Rule ${x.check + 1} did not run: ${x.why}`);
  put("Rows", "", `data rows${r.row_range ? `; the contract expects ${num(r.row_range.min)} to ${num(r.row_range.max)}${r.rows_out ? " (outside)" : ""}` : ""}`, r.rows);
  return rowsAsk(doc, ["Area", "Column", "Finding", "Count"], rows);
}

export function profileRows(doc: number, p: Profile, title: string): RowsAsk {
  const rows: string[][] = [];
  const put = (section: string, item: string, count: number | "" = "", example = "") => rows.push([section, item, String(count), example]);
  put("Column", title);
  put("Cells", "Shown rows", p.rows);
  put("Cells", "Filled", p.rows - p.blanks);
  put("Cells", "Blank", p.blanks);
  if (p.shortest !== null) put("Length", "Shortest (characters)", p.min_len, p.shortest);
  if (p.longest !== null) put("Length", "Longest (characters)", p.max_len, p.longest);
  if (p.mean !== null) put("Numbers", "Average", "", String(p.mean));
  const h = p.histogram;
  if (h) h.counts.forEach((c, i) => put(h.kind === "numbers" ? "Numbers" : h.kind === "dates" ? "Dates" : "Lengths", binLabel(h, i), c));
  for (const s of p.shapes) put("Shape", s.shape, s.count, s.example);
  for (const s of p.rare_shapes) put("Odd shape", s.shape, s.count, s.example);
  if (p.outliers) put("Odd values", `Numbers far from the rest (${num(p.outlier_examples.length)} shown)`, p.outliers, p.outlier_examples.join(", "));
  return rowsAsk(doc, ["Section", "Item", "Count", "Example"], rows);
}

export function relationRows(doc: number, r: RelationsReport, title: (c: number) => string): RowsAsk {
  const rows = r.findings.map((f) => [title(f.a), title(f.b), f.kind === "co_blank" ? "blank together" : f.kind === "one_to_one" ? "one to one" : "settles", percentText(f.there.percent), String(f.there.agreeing), String(f.there.coverage), findingText(f, title), cautions(f).join("; ")]);
  const extra = r.unchecked ? 1 : 0;
  if (extra) rows.push(["", "", "", "", "", "", `Time ran out with ${num(r.unchecked)} pairs of columns not looked at`, ""]);
  return rowsAsk(doc, ["Column", "Other column", "Kind", "Holds in", "Rows agreeing", "Rows counted", "In words", "Cautions"], rows, (r.found ?? r.findings.length) + extra);
}

export function xrayRows(doc: number, columns: XrayReport["columns"], name: (c: number) => string, kind: (k: string) => string): RowsAsk {
  return rowsAsk(
    doc,
    ["Column", "What", "Cells"],
    columns.flatMap((c) => c.kinds.map(([k, n]) => [name(c.col), kind(k), String(n)])),
  );
}

/** X-ray lists only its worst columns: with more, ask again in groups small enough to be listed whole. */
export async function xrayAllColumns(
  first: XrayReport,
  cols: number[],
  width: number,
  ask: (cols: number[]) => Promise<XrayReport>,
): Promise<XrayReport["columns"]> {
  const shown = first.columns.length;
  if ((first.columns_total ?? shown) <= shown) return first.columns;
  const all = cols.length ? cols : Array.from({ length: width }, (_, c) => c);
  const out: XrayReport["columns"] = [];
  for (let i = 0; i < all.length; i += shown) out.push(...(await ask(all.slice(i, i + shown))).columns);
  return out.sort((a, b) => b.cells - a.cells || a.col - b.col);
}
