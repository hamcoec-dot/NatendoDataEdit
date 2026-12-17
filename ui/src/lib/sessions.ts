// Saved sessions (.ndsession): the page's side, as plain functions so they can
// be tested. A session holds paths and settings only, never cell data; the
// app (Rust) writes and reads the file, the page builds each tab's settings
// and puts them back.

import type { Layout, SaveTab, SessionOffered, SessionPreview, SessionPreviewRow, SessionRead, SessionWhere } from "./backend";
import type { Rect } from "./selection";
import type { PrefsData } from "./prefs.svelte";

/** The only settings a session file may carry and apply: how the window
 *  looks. Never privacy or safety settings (private mode, keeping earlier
 *  saves, clipboard protections, the formula guard, recovery, ...): a session
 *  file can never weaken one. */
export const LOOK_KEYS = ["theme", "accent", "font", "fontSize", "zoom", "gridLines", "colLetters", "alignNumbers", "insights", "totals", "totalsShown"] as const;
export type LookKey = (typeof LOOK_KEYS)[number];
export type Look = Partial<Pick<PrefsData, LookKey>>;

/** The look settings now (only LOOK_KEYS are ever read). */
export function lookOf(d: PrefsData): Look {
  const out: Record<string, unknown> = {};
  for (const k of LOOK_KEYS) out[k] = plain(d[k]);
  return out as Look;
}
function plain<T>(v: T): T {
  return v !== null && typeof v === "object" ? (JSON.parse(JSON.stringify(v)) as T) : v;
}

/** A look from a session file (untrusted): only LOOK_KEYS, each checked. */
export function cleanLook(raw: unknown, now: PrefsData): Look {
  const out: Record<string, unknown> = {};
  if (!raw || typeof raw !== "object") return out;
  const r = raw as Record<string, unknown>;
  const bool = (k: LookKey) => typeof r[k] === "boolean" && (out[k] = r[k]);
  if (r.theme === "light" || r.theme === "dark" || r.theme === "system") out.theme = r.theme;
  if (typeof r.accent === "string" && /^#[0-9a-fA-F]{6}$/.test(r.accent)) out.accent = r.accent;
  if (typeof r.font === "string" && r.font.length <= 200 && !/[;{}<>\\]/.test(r.font.replace(/\\"/g, ""))) out.font = r.font;
  if (typeof r.fontSize === "number" && Number.isFinite(r.fontSize)) out.fontSize = Math.min(28, Math.max(9, r.fontSize));
  if (typeof r.zoom === "number" && Number.isFinite(r.zoom)) out.zoom = Math.min(3, Math.max(0.5, Math.round(r.zoom * 10) / 10));
  for (const k of ["gridLines", "colLetters", "alignNumbers", "insights"] as const) bool(k);
  const kinds = ["sum", "average", "count", "numbers", "min", "max", "distinct", "chars"];
  if (typeof r.totals === "string" && kinds.includes(r.totals)) out.totals = r.totals;
  if (Array.isArray(r.totalsShown)) {
    const l = kinds.filter((k) => (r.totalsShown as unknown[]).includes(k));
    if (l.length) out.totalsShown = l;
  }
  // Fonts: only what this app offers or a plain family name (the prefs checker decides).
  void now;
  return out as Look;
}

/** True when the session's look differs from the one in use. */
export function lookDiffers(look: Look, now: PrefsData): boolean {
  return LOOK_KEYS.some((k) => k in look && JSON.stringify(look[k]) !== JSON.stringify(now[k]));
}

/** Put the session's look into the settings: only LOOK_KEYS are written. */
export function applyLook(look: Look, into: PrefsData): void {
  const w = into as unknown as Record<string, unknown>;
  for (const k of LOOK_KEYS) if (k in look) w[k] = look[k];
}

/** What a tab gives for its settings (the app reads these from the tab). */
export interface TabFacts {
  doc: number;
  /** The tab's FULL view (filters, sort, highlights, checks kept). */
  view: unknown;
  /** Layout detection's confidence (null: the user chose the layout). */
  layoutConfidence: number | null;
  layout: Layout;
  lineByLine: boolean;
  /** The encoding the user picked in the picker (null: found by looking). */
  chosenEncoding: string | null;
  cell: { row: number; col: number };
  areas: Rect[];
  top: number;
  left: number;
  title: string | null;
  window: 0 | 1;
  active: boolean;
}

/** One tab as Save session takes it. Read settings go in only where the user chose them. */
export function buildSaveTab(f: TabFacts): SaveTab {
  const chose = f.layoutConfidence === null;
  const read: SessionRead | null = chose || f.chosenEncoding || f.lineByLine ? { layout: chose ? { ...f.layout } : null, encoding: f.chosenEncoding, line_by_line: f.lineByLine } : null;
  const place: SessionWhere = {
    row: f.cell.row,
    col: f.cell.col,
    blocks: f.areas.slice(0, 64).map((a) => [a.row, a.col, a.rows, a.cols]),
    top: f.top,
    left: f.left,
  };
  return { doc: f.doc, view: f.view, read, place, title: f.title, window: f.window, active: f.active };
}

/** Does the layout the file was opened with differ from what the session had? */
export function sameRead(now: { layout: Layout; encoding: string; lineByLine: boolean }, want: SessionRead | null): boolean {
  if (!want) return true;
  if (want.line_by_line !== now.lineByLine) return false;
  if (want.encoding && want.encoding.toLowerCase() !== now.encoding.toLowerCase()) return false;
  const l = want.layout;
  return !l || (l.delimiter === now.layout.delimiter && l.quote === now.layout.quote && l.escape === now.layout.escape && l.merge === now.layout.merge && l.skip_lines === now.layout.skip_lines);
}

/** Which preview rows start ticked: as the app says, but never a network row. */
export function startTicks(rows: SessionPreviewRow[]): Set<number> {
  return new Set(rows.filter((r) => r.ticked && r.status !== "network" && r.status !== "missing" && r.status !== "refused" && r.status !== "private").map((r) => r.id));
}

/** The rows to open, in session order, main window first, then window 2 (kept in order within each). */
export function openOrder(rows: SessionPreviewRow[], ticked: Set<number>): SessionPreviewRow[] {
  const mine = rows.filter((r) => ticked.has(r.id));
  return [...mine.filter((r) => r.window === 0), ...mine.filter((r) => r.window !== 0)];
}

export type OpenMode = "replace" | "add";

/** The question before saving a session when files have unsaved changes (or no file). */
export function saveFirstQuestion(modified: string[], noFile: string[]): { title: string; message: string; buttons: { id: string; label: string; primary?: boolean }[] } {
  const parts: string[] = [];
  if (modified.length) parts.push(`${modified.length === 1 ? "1 file has" : `${modified.length} files have`} unsaved changes: ${list(modified)}.`);
  if (noFile.length) parts.push(`${noFile.length === 1 ? "1 tab has" : `${noFile.length} tabs have`} no file yet: ${list(noFile)}.`);
  return {
    title: "Save the files first?",
    message: `${parts.join(" ")} A session keeps only where files are and how each tab looks, never the data. Saving the files first keeps your undo history. Saving the session anyway reopens those files as last saved${noFile.length ? ", and leaves out tabs with no file" : ""}.`,
    buttons: [
      { id: "files", label: "Save the files first", primary: true },
      { id: "anyway", label: "Save the session anyway" },
      { id: "cancel", label: "Cancel" },
    ],
  };
}
function list(n: string[]): string {
  return n.slice(0, 6).join(", ") + (n.length > 6 ? `, and ${n.length - 6} more` : "");
}

/** One line after a load. */
export function loadSummary(o: { opened: number; changed: string[]; rel: string[]; skipped: number; stopped: boolean; kept: number; notes?: string[] }): string {
  const parts = [`Opened ${o.opened} ${o.opened === 1 ? "file" : "files"}.`];
  if (o.changed.length) parts.push(`Changed since the session was saved: ${list(o.changed)} (filters and sort put back; rows hidden by hand, row heights and selection were not).`);
  if (o.rel.length) parts.push(`Found beside the session file: ${list(o.rel)}.`);
  if (o.kept) parts.push(`${o.kept === 1 ? "1 tab" : `${o.kept} tabs`} could not open in the second window and stayed here.`);
  if (o.skipped) parts.push(`${o.skipped} skipped.`);
  for (const n of o.notes ?? []) parts.push(n);
  if (o.stopped) parts.push("Stopped at your request.");
  return parts.join(" ");
}

/** A network session waiting: ask first. */
export function networkQuestion(o: SessionOffered): { title: string; message: string } {
  return { title: "This session is on a network drive. Read it?", message: `${o.name} is on a network drive. Reading it touches the network; nothing in it opens until you have seen the list and pressed Open.` };
}

/** The "?" help for the Recent sessions search: the file search's, plus has: and tabs:. */
export const SESSION_SEARCH_EXTRA = [
  { q: "has:turnout.csv", says: "a session that holds a file with that name (wildcards work)" },
  { q: "tabs:>5", says: "more than 5 tabs (also tabs:3, tabs:<=2)" },
] as const;

/** Show a preview in words: for the status bar and tests. */
export function previewLine(p: SessionPreview): string {
  const n = p.rows.length;
  return `${p.name}: ${n} ${n === 1 ? "tab" : "tabs"}`;
}

/** A view's column titles still as the placeholder ("Column 3", from a tab never shown). */
export function needsTitles(columns: { title: string }[]): boolean {
  return columns.some((c) => /^Column \d+$/.test(c.title));
}

/** Put the real titles (the title row, fetched) into a view's placeholder titles, as views keep them: 60 characters, one line. */
export function fillTitles<T extends { title: string }>(columns: T[], names: string[]): T[] {
  return columns.map((c, i) => {
    const v = (names[i] ?? "").replace(/[\r\n\t]+/g, " ").slice(0, 60);
    return /^Column \d+$/.test(c.title) && v ? { ...c, title: v } : c;
  });
}

/** Quit asks "Save these tabs as a session?" only for 4 or more tabs a session can keep, never from the second
 *  window, never when the session in use updates itself at quit, and not when that session already holds the same
 *  files in the same order (`current` is null when that is not known: then it asks). */
export function shouldAskSessionOnQuit(o: { pref: boolean; secondWindow: boolean; keepable: number; autoUpdate: boolean; sameAsSession: boolean }): boolean {
  if (!o.pref || o.secondWindow || o.autoUpdate || o.keepable < 4) return false;
  // The session in use already lists exactly these files (same folders, same order): nothing new to save.
  return !o.sameAsSession;
}
