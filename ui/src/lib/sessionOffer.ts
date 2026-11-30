import type { SessionItem } from "./backend";

/** The files from last time worth offering back at start: not gone, and
 *  not open already (a file opened from Windows started the app). */
export function sessionToOffer(items: SessionItem[]): SessionItem[] {
  return items.filter((i) => !i.missing && !i.open);
}

/** What start-up does with last time's files: ask only on a plain start. When Windows started the app to open a
 *  file (a double-click, Open with, a path on the command line), that file is what was wanted: no question. */
export function reopenAtStart(setting: "ask" | "always" | "never", launchedWithFiles: boolean): "ask" | "reopen" | "skip" {
  if (setting === "never") return "skip";
  if (setting === "always") return "reopen";
  return launchedWithFiles ? "skip" : "ask";
}
