// Which cells "shown cells only" and "hidden cells only" take, and how the copy looks. Hidden means rows hidden by
// the row filter or by hand, and columns hidden by Filter columns or by hand.
import type { ColSnap } from "./columns";

/** Every shown row (the engine clamps it). */
export const ALL_ROWS: [number, number][] = [[0, Number.MAX_SAFE_INTEGER]];

export interface Pick {
  hidden_rows: boolean;
  cols: number[];
  /** Nothing is hidden, so this is what is shown. */
  nothing: boolean;
}

/** Of the columns `cols`, spanning `hiddenRows` hidden rows, what "hidden cells only" copies: where the hidden rows
 *  and hidden columns cross; with only one kind hidden, that kind whole; with nothing hidden, what is shown. */
export function hiddenPick(cols: number[], hidden: ReadonlySet<number>, hiddenRows: number): Pick {
  const gone = cols.filter((c) => hidden.has(c));
  return { hidden_rows: hiddenRows > 0, cols: gone.length ? gone : cols, nothing: !gone.length && hiddenRows <= 0 };
}

/** What was copied, for the status line. */
export function hiddenSaid(p: Pick, hidden: ReadonlySet<number>): string {
  if (p.nothing) return "Nothing is hidden, so this is what is shown";
  if (!p.hidden_rows) return "The hidden columns";
  return p.cols.some((c) => hidden.has(c)) ? "The hidden columns of the hidden rows" : "The hidden rows";
}

/** "voters.csv (hidden)", numbered when a tab already has that name. */
export function cellsName(name: string, kind: "shown" | "hidden", taken: readonly string[]): string {
  const used = new Set(taken.map((x) => x.toLowerCase()));
  for (let n = 1; ; n++) {
    const c = n === 1 ? `${name} (${kind})` : `${name} (${kind} ${n})`;
    if (!used.has(c.toLowerCase())) return c;
  }
}

/** The look of columns `cols` as the columns of a new tab: widths, formats and the rest come along, and nothing is
 *  hidden (a hidden column gets back the width it had). */
export function lookFor(look: ColSnap, cols: number[]): ColSnap {
  const to = new Map(cols.map((c, i) => [c, i]));
  const pairs = <T>(list: [number, T][] | undefined): [number, T][] => (list ?? []).flatMap(([c, v]): [number, T][] => (to.has(c) ? [[to.get(c)!, v]] : []));
  const only = (list: number[] | undefined): number[] => (list ?? []).flatMap((c) => (to.has(c) ? [to.get(c)!] : []));
  const was = new Map(look.hiddenWas);
  const widths = look.widths.flatMap(([c, w]): [number, number][] => {
    const full = w || was.get(c);
    return full ? [[c, full]] : [];
  });
  return { defaultWidth: look.defaultWidth, widths: pairs(widths), hiddenWas: [], formats: pairs(look.formats), wraps: only(look.wraps), aligns: pairs(look.aligns), clips: only(look.clips), totals: pairs(look.totals) };
}
