// Filter columns: the rules of its dropdown (as the row filter menu's), its counts and its conditions.

import { backend, errorText, isCmdError, type ColumnFill, type ColumnQuery, type ColumnTest, type Condition, type Rule } from "./backend";
import { conditionOf, formOf, type CondForm } from "./filters";
import { colLetters } from "./goto";
import { rangesOf } from "./columns";

export const COLUMN_FILTER_JOB = "Filtering columns";
export const COLUMN_COUNT_JOB = "Counting columns";
/** Columns listed at once; the rest are found with the search. */
export const LISTED = 2000;

export type LookAt = "name" | "any" | "every";

/** The test the Condition tab's choices make, or what is still missing. */
export function columnTest(look: LookAt, first: CondForm, second: CondForm | null, or: boolean): ColumnTest | string {
  const a = conditionOf(first);
  if (typeof a === "string") return a;
  let b: Condition | null = null;
  if (second) {
    const r = conditionOf(second);
    if (typeof r === "string") return r;
    b = r;
  }
  const rule: Rule = { type: "conditions", first: a, second: b, or };
  return look === "name" ? { type: "name", rule } : { type: "values", rule, every: look === "every" };
}

/** The Condition tab's choices as last run, to open it again. */
export function conditionChoices(query: ColumnQuery | null): { look: LookAt; first: CondForm; second: CondForm | null; or: boolean } | null {
  const t = query?.test;
  if (!t || (t.type !== "name" && t.type !== "values") || t.rule.type !== "conditions") return null;
  const r = t.rule;
  return { look: t.type === "name" ? "name" : t.every ? "every" : "any", first: formOf(r.first), second: r.second ? formOf(r.second) : null, or: !!r.or };
}

export interface ListedColumn {
  col: number;
  label: string;
  letter: string;
}

/** The list's names: the titles (`names`, null without a title row), with the
 *  letter added where two columns have the same one. */
export function columnLabels(count: number, names: string[] | null): ListedColumn[] {
  const titles = Array.from({ length: count }, (_, c) => (names?.[c] ?? "").replace(/[\r\n\t]+/g, " "));
  const seen = new Map<string, number>();
  for (const t of titles) if (t) seen.set(t.toLowerCase(), (seen.get(t.toLowerCase()) ?? 0) + 1);
  return titles.map((t, col) => {
    const letter = colLetters(col);
    const label = !names ? letter : !t ? `Column ${letter}` : seen.get(t.toLowerCase())! > 1 ? `${t} (${letter})` : t;
    return { col, label, letter };
  });
}

/** The columns a search finds: by part of the name, or by the exact letter. */
export function searchColumns(all: ListedColumn[], search: string): ListedColumn[] {
  const s = search.trim().toLowerCase();
  return s ? all.filter((c) => c.label.toLowerCase().includes(s) || c.letter.toLowerCase() === s) : all;
}

/** `unticked` with all of `cols` ticked or unticked. */
export function tickColumns(unticked: ReadonlySet<number>, cols: Iterable<number>, tick: boolean): Set<number> {
  const next = new Set(unticked);
  for (const c of cols) {
    if (tick) next.delete(c);
    else next.add(c);
  }
  return next;
}

/** What OK does with the ticks. `found` is what a search lists (null without
 *  one): only its ticked columns stay. `matches` is false for the columns to
 *  take out of view; `show` the hand-hidden ones that were ticked. A column
 *  hidden by hand and left unticked stays hidden by hand. */
export function ticksToApply(
  count: number,
  unticked: ReadonlySet<number>,
  handHidden: ReadonlySet<number>,
  found: ListedColumn[] | null,
): { matches: boolean[]; show: number[] } | string {
  const matches = new Array<boolean>(count).fill(false);
  if (found) for (const c of found) matches[c.col] = !unticked.has(c.col);
  else for (let c = 0; c < count; c++) matches[c] = !unticked.has(c);
  if (!matches.includes(true)) return "Tick at least one column.";
  return { matches, show: [...handHidden].filter((c) => matches[c]) };
}

let counting: Promise<void> = Promise.resolve();

/** Resolves once the last count has let go of the file. */
export function countsReleased(): Promise<void> {
  return counting;
}

/** Count what the list shows beside each name. Returns how to stop it. */
export function countColumns(doc: number, keepFirst: boolean, show: (c: ColumnFill) => void, failed: (message: string) => void): () => void {
  let live = true;
  let running = false;
  const before = counting;
  counting = (async () => {
    // A stopped count must let go of the file first.
    await before;
    if (!live) return;
    running = true;
    try {
      const c = await backend().columnFillCounts(doc, keepFirst);
      if (live) show(c);
    } catch (e) {
      if (live && !(isCmdError(e) && e.kind === "cancelled")) failed(errorText(e));
    } finally {
      running = false;
    }
  })();
  return () => {
    live = false;
    if (running) void backend().cancelJob(doc, COLUMN_COUNT_JOB).catch(() => {});
  };
}

/** The columns to hide, as ranges (first, past the last). */
export function hideRanges(matches: boolean[]): [number, number][] {
  return rangesOf(matches.flatMap((m, c) => (m ? [] : [c])));
}
