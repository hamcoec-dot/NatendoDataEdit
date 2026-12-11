// Every clipboard write goes through here, so the app knows which tabs the clipboard was filled from: a paste or
// Import from clipboard of data from a private or encrypted tab keeps that tab's marks. (clipmark.test.ts fails on a
// write anywhere else.)
import { backend, type DropArea } from "./backend";

export interface Source {
  id: number;
}

/** The tabs the clipboard was last filled from. */
let last: number[] = [];
export const filledFrom = (id: number): boolean => last.includes(id);

/** The clipboard was just filled from these tabs (none: with nothing of any tab's). */
export function copiedFrom(...tabs: Source[]): void {
  last = tabs.map((t) => t.id);
  for (const id of last) void backend().clipCopied(id).catch(() => {});
}

/** A copy or cut by the browser itself (a text box, selected text). Its event comes before the clipboard is written,
 *  so the engine is told again once the write has landed. */
export function nativeCopy(tabs: Source[]): void {
  for (const ms of [0, 100, 500]) setTimeout(() => copiedFrom(...tabs), ms);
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
export async function engineCopy(from: Source, areas: DropArea[], side: boolean, skip: number[], names: number[] | null): Promise<number | null> {
  const seq = await backend().copyToClipboard(from.id, areas, side, skip, names);
  copiedFrom(from);
  return seq;
}
