// Filter columns: the dialog's count preview and the words it and the status bar use.

import { backend, errorText, isCmdError, type ColumnQuery, type ColumnTest, type Condition, type Rule } from "./backend";
import { conditionOf, type CondForm } from "./filters";
import { rangesOf } from "./columns";

export const COLUMN_FILTER_JOB = "Filtering columns";
export const PREVIEW_WAIT = 250;

export type LookAt = "name" | "values" | "not_empty" | "varied";

/** The test the dialog's choices make, or what is still missing. */
export function columnTest(look: LookAt, every: boolean, first: CondForm, second: CondForm | null, or: boolean): ColumnTest | string {
  if (look === "not_empty" || look === "varied") return { type: look };
  const a = conditionOf(first);
  if (typeof a === "string") return a;
  let b: Condition | null = null;
  if (second) {
    const r = conditionOf(second);
    if (typeof r === "string") return r;
    b = r;
  }
  const rule: Rule = { type: "conditions", first: a, second: b, or };
  return look === "name" ? { type: "name", rule } : { type: "values", rule, every };
}

export type Preview =
  | { state: "counting" }
  | { state: "done"; query: ColumnQuery; matches: boolean[]; count: number }
  | { state: "error"; message: string };

/** Counts as the choices change: after a short pause, one job at a time, the
 *  older one cancelled. */
export function columnPreview(doc: number, show: (p: Preview) => void) {
  let latest = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let running: Promise<void> | null = null;
  function stop(): void {
    latest++;
    clearTimeout(timer);
    if (running) void backend().cancelJob(doc, COLUMN_FILTER_JOB).catch(() => {});
  }
  async function run(n: number, query: ColumnQuery): Promise<void> {
    // The cancelled count must let go of the file first.
    while (running) await running;
    if (n !== latest) return;
    running = backend()
      .columnsMatching(doc, query)
      .then(
        (matches) => {
          if (n === latest) show({ state: "done", query, matches, count: matches.filter(Boolean).length });
        },
        (e: unknown) => {
          if (n === latest && !(isCmdError(e) && e.kind === "cancelled")) show({ state: "error", message: errorText(e) });
        },
      )
      .finally(() => (running = null));
  }
  return {
    /** A query to count, or what is missing from the choices. */
    ask(query: ColumnQuery | string): void {
      stop();
      if (typeof query === "string") {
        show({ state: "error", message: query });
        return;
      }
      show({ state: "counting" });
      const n = latest;
      timer = setTimeout(() => void run(n, query), PREVIEW_WAIT);
    },
    stop,
  };
}

/** The columns to hide, as ranges (first, past the last). */
export function hideRanges(matches: boolean[]): [number, number][] {
  return rangesOf(matches.flatMap((m, c) => (m ? [] : [c])));
}
