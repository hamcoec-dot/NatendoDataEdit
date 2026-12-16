// Undo history kept after closing: the page's small part of it. The app keeps
// the steps themselves (encrypted); the page adds which steps had checkpoints.

import type { Checkpoint } from "./backend";

/** What the page gives with a tab's kept history: its checkpoints (step id, name), capped. */
export interface JournalPage {
  checkpoints: [number, string][];
}

export const MAX_KEPT_CHECKPOINTS = 50;

export function journalPage(cps: Pick<Checkpoint, "id" | "name">[]): JournalPage {
  return { checkpoints: cps.slice(0, MAX_KEPT_CHECKPOINTS).map((c) => [c.id, c.name.slice(0, 100)] as [number, string]) };
}

/** The checkpoints of a restored history under their new step ids (those the app did not carry over are dropped). */
export function remapCheckpoints(page: unknown, steps: [number, number][]): [number, string][] {
  const list = (page as Partial<JournalPage> | null)?.checkpoints;
  if (!Array.isArray(list)) return [];
  const to = new Map(steps);
  return list.flatMap((c) => {
    const n = Array.isArray(c) && typeof c[0] === "number" ? to.get(c[0]) : undefined;
    return n === undefined ? [] : [[n, String(c[1] ?? "")] as [number, string]];
  });
}

/** Keep a closed tab's history only when the setting is on and the tab has nothing unsaved. */
export function shouldKeep(keepUndo: boolean, modified: boolean, hasFile: boolean): boolean {
  return keepUndo && !modified && hasFile;
}
