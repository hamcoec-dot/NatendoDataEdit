// Closing the Find bar clears the find highlights (and the Replace preview) on every open tab, not only the
// tab on screen: the bar follows you from tab to tab, so each tab you searched keeps its own highlights.

/** The parts of a tab that Find touches. */
export interface FindTabState {
  id: number;
  findSpec: unknown;
  findCount: number | null;
  findHits: Set<string>;
  findVersion: number;
  ghostWant: unknown;
  ghostCount: unknown;
  ghosts: Map<string, unknown>;
  ghostSkip: Set<string>;
  ghostVersion: number;
  onRedraw?: (() => void) | null;
}

/** Clears Find on one tab and stops its running count. */
export function clearFindOn(tab: FindTabState, cancel: (id: number) => void): void {
  cancel(tab.id);
  tab.findSpec = null;
  tab.findCount = null;
  if (tab.findHits.size) tab.findHits = new Set();
  tab.ghostWant = null;
  tab.ghostCount = null;
  tab.ghosts = new Map();
  tab.ghostSkip = new Set();
  tab.ghostVersion++;
  tab.findVersion++;
  tab.onRedraw?.();
}

/** Clears Find on every tab. */
export function clearFindOnAll(tabs: readonly FindTabState[], cancel: (id: number) => void): void {
  for (const t of tabs) clearFindOn(t, cancel);
}
