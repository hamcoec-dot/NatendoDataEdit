// Every clipboard write goes through here, so the app knows which tabs the clipboard was filled from: a paste or
// Import from clipboard of data from a private or encrypted tab keeps that tab's marks. (clipmark.test.ts fails on a
// write anywhere else.)
import { backend, type DropArea } from "./backend";

/** What copied data came from: a tab, or (not open) a file, an import screen's preview, the files of a combine. */
export type Source = { id: number } | { file: string } | { preview: number } | { combine: number };

/** The tabs the clipboard was last filled from. */
let last: number[] = [];
export const filledFrom = (id: number): boolean => last.includes(id);

/** Counts copies, so a newer one ends the waiting for an older one. */
let turn = 0;

function tell(from: Source[]): void {
  last = from.flatMap((s) => ("id" in s ? [s.id] : []));
  for (const id of last) void backend().clipCopied(id).catch(() => {});
  const files = from.flatMap((s) => ("file" in s ? [s.file] : []));
  const previews = from.flatMap((s) => ("preview" in s ? [s.preview] : []));
  const combine = from.flatMap((s) => ("combine" in s ? [s.combine] : []))[0] ?? null;
  if (files.length || previews.length || combine !== null) void backend().clipCopiedFiles(files, previews, combine).catch(() => {});
}

/** The clipboard was just filled from these (none: with nothing of any tab's). */
export function copiedFrom(...from: Source[]): void {
  turn++;
  tell(from);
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
export async function nativeCopy(from: Source[]): Promise<void> {
  const mine = ++turn;
  const count = () => backend().clipboardSeq().catch(() => null);
  tell(from);
  const before = await count();
  for (const ms of [20, 80, 100, 300, 500, 500, 500]) {
    await new Promise((r) => setTimeout(r, ms));
    if (mine !== turn) return;
    const now = await count();
    tell(from);
    if (before !== null && now !== null && now !== before) return;
  }
}

export async function writeClipboard(text: string, from: Source[]): Promise<void> {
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
