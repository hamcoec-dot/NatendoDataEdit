// Every clipboard write goes through here, so the app knows which tabs the clipboard was filled from: a paste or
// Import from clipboard of data from a private or encrypted tab keeps that tab's marks. (clipmark.test.ts fails on a
// write anywhere else.)
import { backend, type CellsPart, type DropArea } from "./backend";

/** What copied data came from: a tab, or something not open: an import screen's preview, the files of a combine, or
 *  files the engine kept itself (folder-search results, the picked patch or database). Never a file by name. */
export type Source = { id: number } | { preview: number } | { combine: number } | { folderSearch: true } | { patch: true } | { database: true };

/** The tabs the clipboard was last filled from. */
let last: number[] = [];
export const filledFrom = (id: number): boolean => last.includes(id);

/** Counts copies, so a newer one ends the waiting for an older one. */
let turn = 0;

/** Split `from` into the IDs and flags the engine expects. */
function parts(from: Source[]): {
  docs: number[];
  previews: number[];
  combine: number | null;
  kept: { folderSearch: boolean; patch: boolean; database: boolean };
} {
  return {
    docs: from.flatMap((s) => ("id" in s ? [s.id] : [])),
    previews: from.flatMap((s) => ("preview" in s ? [s.preview] : [])),
    combine: from.flatMap((s) => ("combine" in s ? [s.combine] : []))[0] ?? null,
    kept: {
      folderSearch: from.some((s) => "folderSearch" in s),
      patch: from.some((s) => "patch" in s),
      database: from.some((s) => "database" in s),
    },
  };
}

/** Done when the engine has been told. */
async function tell(from: Source[]): Promise<void> {
  const { docs, previews, combine, kept } = parts(from);
  last = docs;
  const told = last.map((id) => backend().clipCopied(id).catch(() => {}));
  if (previews.length || combine !== null || kept.folderSearch || kept.patch || kept.database) told.push(backend().clipCopiedFiles(previews, combine, kept).catch(() => {}));
  await Promise.all(told);
}

/** The clipboard was just filled from these (none: with nothing of any tab's). */
export function copiedFrom(...from: Source[]): void {
  turn++;
  void tell(from);
}

/** What open dialogs and lists show besides the tab on screen. */
const screens = new Set<() => Source[]>();
export function showing(from: () => Source[]): () => void {
  screens.add(from);
  return () => void screens.delete(from);
}
export const onScreen = (): Source[] => [...screens].flatMap((f) => f());

/** A copy or cut by the browser itself (a text box, selected text). Its event comes before the clipboard is written,
 *  so the engine is told again until Windows' change count moves (or for 2 seconds). */
export function nativeCopy(from: Source[]): Promise<void> {
  const done: Promise<void> = tellUntilWritten(from).finally(() => {
    if (pending === done) pending = null;
  });
  return (pending = done);
}

/** The browser's own copy still being told, if any. */
let pending: Promise<void> | null = null;

async function tellUntilWritten(from: Source[]): Promise<void> {
  const mine = ++turn;
  const count = () => backend().clipboardSeq().catch(() => null);
  let told = tell(from);
  const before = await count();
  for (const ms of [20, 80, 100, 300, 500, 500, 500]) {
    await new Promise((r) => setTimeout(r, ms));
    if (mine !== turn) return;
    const now = await count();
    told = tell(from);
    if (before !== null && now !== null && now !== before) break;
  }
  await told;
}

/** A paste into `doc` is starting. While a copy by the browser is still being told, it is waited for (2 seconds at
 *  most) and the engine asked again; the first ask is not held back. */
export async function clipPasting(doc: number): Promise<void> {
  const ask = () => backend().clipPasting(doc).catch(() => {});
  const waiting = pending;
  const first = ask();
  if (!waiting) return first;
  await first;
  await Promise.race([waiting, new Promise((r) => setTimeout(r, 2000))]);
  await ask();
}

export async function writeClipboard(text: string, from: Source[]): Promise<void> {
  if (from.length > 0) {
    const { docs, previews, combine, kept } = parts(from);
    const priv = await backend()
      .sourcesPrivate(docs, previews, combine, kept)
      .catch(() => true);
    if (priv) {
      await backend().clipboardWritePrivate(text);
      copiedFrom(...from);
      return;
    }
  }
  await navigator.clipboard.writeText(text);
  copiedFrom(...from);
}

export async function writeClipboardItems(items: ClipboardItems, from: Source[]): Promise<void> {
  await navigator.clipboard.write(items);
  copiedFrom(...from);
}

/** A large copy, put on the clipboard by the engine. */
export async function engineCopy(from: { id: number }, areas: DropArea[], side: boolean, skip: number[], names: number[] | null): Promise<number | null> {
  const seq = await backend().copyToClipboard(from.id, areas, side, skip, names);
  copiedFrom(from);
  return seq;
}

/** Hidden cells (or, with none, the shown ones), put on the clipboard by the engine. */
export async function engineCopyPart(from: { id: number }, rows: [number, number][], part: CellsPart, header: boolean): Promise<number | null> {
  const seq = await backend().copyPartToClipboard(from.id, rows, part, header);
  copiedFrom(from);
  return seq;
}
