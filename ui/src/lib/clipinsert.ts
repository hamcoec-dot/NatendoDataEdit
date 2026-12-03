// Insert copied rows or columns (Excel's Ctrl+Shift++ after a copy): what was copied goes in as new rows above
// the selection, or new columns before it, instead of over the cells there. The values are always the clipboard
// text (what was copied, shown rows only, as Paste reads it); widths and formats come from the source only while
// it is unchanged since the copy.

/** What the last Copy of whole rows or columns was (null after any other copy or cut). */
export interface CopyRec {
  /** The tab it was copied from. */
  from: number;
  kind: "rows" | "cols";
  rect: { row: number; rows: number; col: number; cols: number };
  /** The columns the clipboard text holds, in order, when some of the block was hidden at the copy; null: all of
   *  `rect` (see `heldCols`). */
  cols: number[] | null;
  /** The text put on the clipboard. */
  clip: string;
  /** The source's history position at the copy: its widths and formats are read only while it is the same. */
  pos: number;
  /** The source had a title row. */
  header: boolean;
  /** The source was private or encrypted at the copy. */
  shut: boolean;
}

/** The clipboard as it is now, against this app's last copy: true unchanged, false another program changed it,
 *  null not known (it is checked again when the insert runs). */
export type ClipNow = boolean | null;

/** The insert-copied key: Ctrl with any key that types "+" (Ctrl+Shift+= on a US keyboard; the "+" key of its own,
 *  with no Shift, on German, Nordic, Swiss and other layouts), and Ctrl+NumpadAdd. Never with Alt or AltGr (Ctrl+Alt
 *  is AltGr on Windows, which types characters). */
export function isInsertCopiedKey(e: Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"> & { getModifierState?: (k: string) => boolean }): boolean {
  if (!(e.ctrlKey || e.metaKey) || e.altKey || e.getModifierState?.("AltGraph")) return false;
  return e.code === "NumpadAdd" || e.key === "+";
}

export type Offer = { ok: true; kind: "rows" | "cols"; count: number } | { ok: false; why: string };

/** Whether Insert copied may run now, and why not. */
export function insertOffer(rec: CopyRec | null, now: ClipNow): Offer {
  if (!rec) return { ok: false, why: "Copy whole rows or whole columns first (Ctrl+C), then pick where they go" };
  if (now === false) return { ok: false, why: "The clipboard holds something from another program" };
  return { ok: true, kind: rec.kind, count: rec.kind === "rows" ? rec.rect.rows : (rec.cols?.length ?? rec.rect.cols) };
}

/** The columns a copy of `rect` holds when some are hidden (they are left out of the copied text, so their titles,
 *  widths and formats must be left out too); null when none of them is. */
export function copiedCols(rect: { col: number; cols: number }, hidden: readonly number[]): number[] | null {
  const end = rect.col + rect.cols;
  const skip = new Set(hidden.filter((c) => c >= rect.col && c < end));
  if (!skip.size) return null;
  const out: number[] = [];
  for (let c = rect.col; c < end; c++) if (!skip.has(c)) out.push(c);
  return out;
}

/** The columns in a copy's text. */
export function heldCols(rec: Pick<CopyRec, "rect" | "cols">): number[] {
  return rec.cols ?? Array.from({ length: rec.rect.cols }, (_, k) => rec.rect.col + k);
}

/** The block's columns the copy left out (hidden then). */
export function leftOutCols(rec: Pick<CopyRec, "rect" | "cols">): number[] {
  if (!rec.cols) return [];
  const held = new Set(rec.cols);
  const out: number[] = [];
  for (let c = rec.rect.col; c < rec.rect.col + rec.rect.cols; c++) if (!held.has(c)) out.push(c);
  return out;
}

/** Copied whole rows put back to their full width: value k goes to column `cols[k]`, the left-out ones are empty. */
export function widenRows(rows: readonly string[][], rect: { col: number; cols: number }, cols: readonly number[]): string[][] {
  return rows.map((row) => {
    const line = new Array<string>(rect.cols).fill("");
    row.forEach((v, k) => {
      const c = cols[k];
      if (c !== undefined) line[c - rect.col] = v;
    });
    return line;
  });
}

/** The menu words for it. */
export function insertLabel(o: Offer): string {
  if (!o.ok) return "Insert copied rows or columns";
  const n = o.count.toLocaleString();
  return o.kind === "rows" ? `Insert ${o.count === 1 ? "1 copied row" : `${n} copied rows`} above` : `Insert ${o.count === 1 ? "1 copied column" : `${n} copied columns`} left`;
}
