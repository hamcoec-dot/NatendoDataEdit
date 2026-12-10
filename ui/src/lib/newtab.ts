// "Put the result in a new tab": the new tab's name, the titles of columns
// brought in by a join, and what the status line says.
import type { DataOp, OpReport } from "./backend";

const WHAT: Partial<Record<DataOp["op"] | "recipe", string>> = {
  join: "joined",
  append: "appended",
  remove_duplicates: "no duplicates",
  merge_rows: "merged rows",
  split_rows: "split rows",
  explode_rows: "exploded",
  explode_columns: "exploded",
  arrange: "columns",
  recipe: "recipe",
};

/** "voters.csv" after a join: "voters (joined)", then "voters (joined 2)". */
export function newTabName(source: string, op: DataOp["op"] | "recipe", taken: readonly string[]): string {
  const base = source.replace(/\.[A-Za-z0-9]{1,8}$/, "");
  const what = WHAT[op] ?? "result";
  const used = new Set(taken.map((x) => x.toLowerCase()));
  for (let n = 1; ; n++) {
    const c = n === 1 ? `${base} (${what})` : `${base} (${what} ${n})`;
    if (!used.has(c.toLowerCase())) return c;
  }
}

/** The brought-in titles, kept apart from the ones before them as the engine
 *  does it: "City (other)", then "City (other 2)". */
export function apartTitles(mine: readonly string[], theirs: readonly string[]): string[] {
  const key = (t: string) => t.trim().toLowerCase();
  const used = new Set(mine.map(key));
  return theirs.map((t) => {
    let c = t;
    for (let n = 1; used.has(key(c)); n++) c = n === 1 ? `${t} (other)` : `${t} (other ${n})`;
    used.add(key(c));
    return c;
  });
}

const some = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;

/** There was nothing to do. */
export function nothingWords(op: DataOp["op"] | "recipe"): string {
  const why: Partial<Record<DataOp["op"] | "recipe", string>> = {
    remove_duplicates: "No duplicates found",
    merge_rows: "No rows share those values",
    split_rows: "No cell contains that separator",
    recipe: "The recipe changed nothing",
  };
  return `${why[op] ?? "There was nothing to change"}, so no new tab was made.`;
}

/** What the command did, for the status line (a join says more: see joinSummary). */
export function didWords(op: DataOp, rep: OpReport): string {
  switch (op.op) {
    case "remove_duplicates":
      return (
        `Removed ${some(rep.rows, "duplicate row")} (${some(rep.groups, "group")}).` +
        (rep.left ? ` ${some(rep.left, "copy", "copies")} had a date that could not be read and were not kept over a copy with one.` : "")
      );
    case "merge_rows":
      return `Merged ${some(rep.rows + rep.groups, "row")} into ${some(rep.groups, "row")}.`;
    case "split_rows":
      return `Added ${some(rep.rows, "row")}.`;
    case "explode_rows":
    case "explode_columns": {
      const bad = rep.explode?.bad ? ` ${some(rep.explode.bad, "cell")} did not parse and stayed as before.` : "";
      return (op.op === "explode_rows" ? `Added ${some(rep.rows, "row")}.` : `Added ${some(rep.cols, "column")}.`) + bad;
    }
    case "arrange":
      return `Kept ${some(op.spec.order.length, "column")}.`;
    default:
      return "";
  }
}

export function madeWords(name: string, did: string): string {
  return `${did ? `${did} ` : ""}The result is in the new tab "${name}" (not saved yet: Ctrl+S). The tab you started from is unchanged.`;
}
