import { describe, expect, it } from "vitest";
import { MockBackend } from "./mock";
import { journalPage, remapCheckpoints, shouldKeep } from "./journal";
import { parsePrefs, type PrefsData } from "./prefs.svelte";
import { applyLook, buildSaveTab, fillTitles, needsTitles, cleanLook, loadSummary, LOOK_KEYS, lookDiffers, lookOf, openOrder, sameRead, saveFirstQuestion, shouldAskSessionOnQuit, startTicks, type TabFacts } from "./sessions";
import type { SaveTab, SessionPreviewRow } from "./backend";

const facts = (over: Partial<TabFacts> = {}): TabFacts => ({
  doc: 7,
  view: { version: 1, name: "a.csv", filter: { text: "made-up value" }, columns: [{ title: "Made Title" }] },
  layoutConfidence: 0.9,
  layout: { delimiter: ",", quote: '"', escape: null, merge: false, skip_lines: 0 },
  lineByLine: false,
  chosenEncoding: null,
  cell: { row: 3, col: 2 },
  areas: [{ row: 3, col: 2, rows: 4, cols: 2 }],
  top: 10,
  left: 1,
  title: null,
  window: 0,
  active: true,
  ...over,
});

describe("SaveTab building", () => {
  it("keeps read settings only where the user chose them", () => {
    expect(buildSaveTab(facts()).read).toBeNull();
    const chose = buildSaveTab(facts({ layoutConfidence: null, layout: { delimiter: "|", quote: null, escape: null, merge: true, skip_lines: 2 } }));
    expect(chose.read?.layout).toEqual({ delimiter: "|", quote: null, escape: null, merge: true, skip_lines: 2 });
    expect(chose.read?.encoding).toBeNull();
    const enc = buildSaveTab(facts({ chosenEncoding: "windows-1252" }));
    expect(enc.read).toEqual({ layout: null, encoding: "windows-1252", line_by_line: false });
    expect(buildSaveTab(facts({ lineByLine: true })).read?.line_by_line).toBe(true);
  });
  it("keeps the FULL view (filter text, titles), place, title and window", () => {
    const t = buildSaveTab(facts({ title: "My name", window: 1 }));
    expect(JSON.stringify(t.view)).toContain("made-up value");
    expect(JSON.stringify(t.view)).toContain("Made Title");
    expect(t.title).toBe("My name");
    expect(t.window).toBe(1);
    expect(t.place).toEqual({ row: 3, col: 2, blocks: [[3, 2, 4, 2]], top: 10, left: 1 });
    expect(t.active).toBe(true);
  });
  it("caps selection blocks at 64", () => {
    const areas = Array.from({ length: 100 }, (_, i) => ({ row: i, col: 0, rows: 1, cols: 1 }));
    expect(buildSaveTab(facts({ areas })).place.blocks).toHaveLength(64);
  });
  it("sameRead says when a tab must be read again", () => {
    const now = { layout: { delimiter: ",", quote: '"', escape: null, merge: false, skip_lines: 0 }, encoding: "UTF-8", lineByLine: false };
    expect(sameRead(now, null)).toBe(true);
    expect(sameRead(now, { layout: null, encoding: "utf-8", line_by_line: false })).toBe(true);
    expect(sameRead(now, { layout: { ...now.layout, delimiter: ";" }, encoding: null, line_by_line: false })).toBe(false);
    expect(sameRead(now, { layout: null, encoding: "windows-1252", line_by_line: false })).toBe(false);
    expect(sameRead(now, { layout: null, encoding: null, line_by_line: true })).toBe(false);
  });
});

describe("look whitelist", () => {
  const defaults = parsePrefs(null);
  const outside = (Object.keys(defaults) as (keyof PrefsData)[]).filter((k) => !(LOOK_KEYS as readonly string[]).includes(k));
  it("lookOf reads only LOOK_KEYS", () => {
    expect(Object.keys(lookOf(defaults)).sort()).toEqual([...LOOK_KEYS].sort());
  });
  it("every look key is a real setting", () => {
    for (const k of LOOK_KEYS) expect(k in defaults).toBe(true);
  });
  it("cleanLook and applyLook never write a setting outside LOOK_KEYS", () => {
    expect(outside.length).toBeGreaterThan(20);
    // A hostile session file names every setting there is, with a value that would change it.
    const hostile: Record<string, unknown> = {};
    for (const k of Object.keys(defaults)) hostile[k] = k === "privacyWarnings" || k === "csvFormulaGuard" ? false : "x";
    Object.assign(hostile, { privacyWarnings: false, csvFormulaGuard: false, keepEarlierSaves: true, autosave: false, zoom: 2, theme: "dark" });
    const look = cleanLook(hostile, defaults);
    expect(Object.keys(look).every((k) => (LOOK_KEYS as readonly string[]).includes(k))).toBe(true);
    const into = parsePrefs(null);
    applyLook(look, into);
    const before = parsePrefs(null);
    for (const k of outside) expect(into[k], k).toEqual(before[k]);
    expect(into.zoom).toBe(2);
    expect(into.theme).toBe("dark");
    // Even a look object that was not cleaned cannot write elsewhere.
    const into2 = parsePrefs(null);
    applyLook({ privacyWarnings: false, keepEarlierSaves: true } as never, into2);
    for (const k of outside) expect(into2[k], k).toEqual(before[k]);
  });
  it("cleans values", () => {
    const l = cleanLook({ zoom: 99, fontSize: 2, accent: "red", theme: "neon", gridLines: "yes", totalsShown: ["nope"] }, defaults);
    expect(l).toEqual({ zoom: 3, fontSize: 9 });
  });
  it("lookDiffers only for look keys", () => {
    expect(lookDiffers({ zoom: 1 }, defaults)).toBe(false);
    expect(lookDiffers({ zoom: 1.5 }, defaults)).toBe(true);
    expect(lookDiffers({}, defaults)).toBe(false);
  });
});

const row = (over: Partial<SessionPreviewRow>): SessionPreviewRow => ({ id: 0, name: "a.csv", folder: "Made", status: "ok", note: null, ticked: true, rel_used: false, layout_only: false, window: 0, active: false, title: null, ...over });

describe("preview", () => {
  it("ticks rows as the app says, but never a network, missing, refused or private row", () => {
    const rows = [
      row({ id: 0 }),
      row({ id: 1, status: "changed" }),
      row({ id: 2, status: "network", ticked: true }),
      row({ id: 3, status: "missing", ticked: true }),
      row({ id: 4, status: "ok", ticked: false }),
      row({ id: 5, status: "refused", ticked: true }),
      row({ id: 6, status: "private", ticked: true }),
    ];
    expect([...startTicks(rows)]).toEqual([0, 1]);
  });
  it("opens in session order, the second window's tabs after the main ones", () => {
    const rows = [row({ id: 0, window: 1 }), row({ id: 1 }), row({ id: 2, window: 1 }), row({ id: 3 }), row({ id: 4 })];
    expect(openOrder(rows, new Set([0, 1, 2, 3])).map((r) => r.id)).toEqual([1, 3, 0, 2]);
  });
  it("sums up a load in one line", () => {
    const t = loadSummary({ opened: 3, changed: ["b.csv"], rel: ["c.csv"], skipped: 1, stopped: false, kept: 0 });
    expect(t).toMatch(/Opened 3 files/);
    expect(t).toMatch(/b\.csv/);
    expect(t).toMatch(/Found beside the session file: c\.csv/);
    expect(t).toMatch(/1 skipped/);
  });
});

describe("the unsaved-changes question", () => {
  it("offers save first, save anyway and cancel, and names the files", () => {
    const q = saveFirstQuestion(["a.csv", "b.csv"], ["Untitled"]);
    expect(q.buttons.map((b) => b.id)).toEqual(["files", "anyway", "cancel"]);
    expect(q.buttons[0]).toMatchObject({ label: "Save the files first", primary: true });
    expect(q.buttons[1]!.label).toBe("Save the session anyway");
    expect(q.message).toMatch(/a\.csv, b\.csv/);
    expect(q.message).toMatch(/Untitled/);
    expect(q.message).toMatch(/undo history/);
  });
});

async function withFiles(m: MockBackend, paths: string[]): Promise<number[]> {
  const ids: number[] = [];
  const docs = (m as unknown as { docs: Map<number, { info: { path: string | null; name: string } }> }).docs;
  for (const p of paths) {
    const d = await m.newDocument();
    docs.get(d.id)!.info.path = p;
    docs.get(d.id)!.info.name = p.split("/").at(-1)!;
    ids.push(d.id);
  }
  return ids;
}
const saveTab = (doc: number, over: Partial<TabFacts> = {}): SaveTab => buildSaveTab(facts({ doc, ...over }));

describe("sessions in the stand-in backend", () => {
  it("saves, shows the list first, opens a tab by id and leaves no trace on Cancel", async () => {
    const m = new MockBackend();
    const ids = await withFiles(m, ["C:/Made/a.csv", "C:/Made/b.csv", "//server/x/c.csv"]);
    const sum = await m.namedSessionSave(ids.map((i) => saveTab(i)), { zoom: 1.2 }, false, true, false);
    expect(sum).toMatchObject({ name: "Work.ndsession", kept: 3 });
    expect((await m.recentSessions({})).items).toHaveLength(1);
    const p = (await m.namedSessionPick())!;
    expect(p.rows.map((r) => r.status)).toEqual(["open", "open", "network"]);
    for (const i of ids) await m.closeDocument(i);
    const q = (await m.namedSessionPick())!;
    expect(q.rows.map((r) => [r.status, r.ticked])).toEqual([["ok", true], ["ok", true], ["network", false]]);
    expect(m.calls.some((c) => c.startsWith("namedSessionOpenTab"))).toBe(false);
    await m.namedSessionCancel();
    await expect(m.namedSessionOpenTab(0)).rejects.toBeTruthy();
    expect((await m.namedSessionCurrent()).name).toBe("Work.ndsession");
  });
  it("the session in use holds the same files only with the same folders and order", async () => {
    const m = new MockBackend();
    const ids = await withFiles(m, ["C:/A/a.csv", "C:/A/b.csv", "C:/A/c.csv", "C:/A/d.csv"]);
    await m.namedSessionSave(ids.map((i) => saveTab(i)), null, false, true, false);
    expect(await m.namedSessionHolds(ids)).toBe(true);
    expect(await m.namedSessionHolds([...ids].reverse())).toBe(false);
    // Same names, other folder: not the same files.
    const other = await withFiles(m, ["C:/B/a.csv", "C:/B/b.csv", "C:/B/c.csv", "C:/B/d.csv"]);
    expect(await m.namedSessionHolds(other)).toBe(false);
  });
  it("layout only keeps no filter text or titles", async () => {
    const m = new MockBackend();
    const [a] = await withFiles(m, ["C:/Made/a.csv"]);
    await m.namedSessionSave([saveTab(a!)], null, true, true, false);
    const kept = JSON.stringify(m.sessionFiles.get("Work.ndsession"));
    expect(kept).not.toContain("made-up value");
    expect(kept).not.toContain("Made Title");
  });
  it("a missing file is found again, and a changed one says so", async () => {
    const m = new MockBackend();
    const ids = await withFiles(m, ["C:/Made/a.csv", "C:/Made/b.csv"]);
    await m.namedSessionSave(ids.map((i) => saveTab(i)), null, false, true, false);
    for (const i of ids) await m.closeDocument(i);
    m.sessionGone.add("C:/Made/a.csv");
    m.sessionChanged.add("C:/Made/b.csv");
    const p = (await m.namedSessionPick())!;
    expect(p.rows.map((r) => r.status)).toEqual(["missing", "changed"]);
    m.sessionFindPath = "C:/Made/moved/a.csv";
    const found = await m.namedSessionFind(0);
    expect(found?.status).toBe("ok");
    const o = await m.namedSessionOpenTab(1);
    expect(o.place.changed).toBe(true);
    expect((await m.namedSessionFinish(true)).name).toBe("Work.ndsession");
  });
  it("a cancelled Save dialog saves nothing; Close session forgets the session", async () => {
    const m = new MockBackend();
    const [a] = await withFiles(m, ["C:/Made/a.csv"]);
    m.sessionDialogName = null;
    expect(await m.namedSessionSave([saveTab(a!)], null, false, true, false)).toBeNull();
    m.sessionDialogName = "S.ndsession";
    await m.namedSessionSave([saveTab(a!)], null, false, false, true);
    expect((await m.namedSessionCurrent()).update_on_quit).toBe(true);
    await m.namedSessionClose();
    expect((await m.namedSessionCurrent()).name).toBeNull();
  });
});

describe("Recent sessions in the stand-in backend", () => {
  async function seeded(): Promise<MockBackend> {
    const m = new MockBackend();
    const ids = await withFiles(m, ["C:/Made/turnout.csv", "C:/Made/roster.csv", "C:/Made/ballots.csv", "C:/Made/a.csv", "C:/Made/b.csv", "C:/Made/c.csv", "C:/Made/d.csv"]);
    m.sessionDialogName = "Election night.ndsession";
    await m.namedSessionSave(ids.map((i) => saveTab(i)), null, false, true, false);
    m.sessionDialogName = "Small.ndsession";
    await m.namedSessionSave([saveTab(ids[0]!)], null, false, true, false);
    return m;
  }
  it("searches by name, has: and tabs:", async () => {
    const m = await seeded();
    expect((await m.recentSessions({ text: "election" })).items.map((i) => i.name)).toEqual(["Election night.ndsession"]);
    expect((await m.recentSessions({ text: "has:roster.csv" })).items.map((i) => i.name)).toEqual(["Election night.ndsession"]);
    expect((await m.recentSessions({ text: "has:turn*" })).matched).toBe(2);
    expect((await m.recentSessions({ text: "tabs:>5" })).items.map((i) => i.name)).toEqual(["Election night.ndsession"]);
    expect((await m.recentSessions({ text: "tabs:1" })).items.map((i) => i.name)).toEqual(["Small.ndsession"]);
    const r = await m.recentSessions({ text: "zzz", seq: 4 });
    expect(r.matched).toBe(0);
    expect(r.seq).toBe(4);
    expect(m.calls).toContain("recentSessions:has:roster.csv");
  });
  it("pins to the top, expands files, removes, renames and forgets", async () => {
    const m = await seeded();
    const l = await m.recentSessions({});
    expect(l.items.map((i) => i.name)).toEqual(["Small.ndsession", "Election night.ndsession"]);
    const old = l.items[1]!;
    await m.recentSessionPin(old.id, true);
    expect((await m.recentSessions({})).items[0]!.pinned).toBe(true);
    expect((await m.recentSessionFiles(old.id)).map((f) => f.name)).toContain("roster.csv");
    await expect(m.recentSessionRename(old.id, "bad/name")).rejects.toMatchObject({ kind: "invalid" });
    await m.recentSessionRename(old.id, "Night");
    expect((await m.recentSessions({ text: "night" })).items[0]!.name).toBe("Night.ndsession");
    await m.recentSessionRemove([old.id]);
    expect((await m.recentSessions({})).total).toBe(1);
    await m.recentSessionClear();
    expect((await m.recentSessions({})).total).toBe(0);
  });
  it("a network session is not shown in Explorer until allowed", async () => {
    const m = new MockBackend();
    const [a] = await withFiles(m, ["C:/Made/a.csv"]);
    m.sessionDialogName = "//server/share/N.ndsession";
    await m.namedSessionSave([saveTab(a!)], null, false, true, false);
    const s = (await m.recentSessions({})).items[0]!;
    expect(s.network).toBe(true);
    await expect(m.recentSessionShow(s.id, false)).rejects.toMatchObject({ kind: "network" });
    await expect(m.recentSessionShow(s.id, true)).resolves.toBeUndefined();
    expect(await m.recentSessionLoad(s.id)).toEqual({ name: "//server/share/N.ndsession", network: true });
  });
});

describe("Save session by name", () => {
  it("saves under a name, asks before replacing, refuses bad names", async () => {
    const m = new MockBackend();
    const [a] = await withFiles(m, ["C:/Made/a.csv"]);
    const t = [saveTab(a!)];
    await expect(m.namedSessionSave(t, null, false, true, false, "  ", false)).rejects.toMatchObject({ kind: "invalid" });
    await expect(m.namedSessionSave(t, null, false, true, false, "a/b", false)).rejects.toMatchObject({ kind: "invalid" });
    expect((await m.namedSessionSave(t, null, false, true, false, "Night", false))?.name).toBe("Night.ndsession");
    await expect(m.namedSessionSave(t, null, false, true, false, "Night", false)).rejects.toMatchObject({ kind: "exists" });
    expect((await m.namedSessionSave(t, null, false, true, false, "Night", true))?.name).toBe("Night.ndsession");
    expect(m.calls).toContain("namedSessionSave:1:full:new:Night:replace");
  });
});

describe("undo history kept after closing", () => {
  it("keeps only for a saved file with the setting on", () => {
    expect(shouldKeep(true, false, true)).toBe(true);
    expect(shouldKeep(true, true, true)).toBe(false);
    expect(shouldKeep(false, false, true)).toBe(false);
    expect(shouldKeep(true, false, false)).toBe(false);
  });
  it("the pref off clears everything that was kept", async () => {
    const m = new MockBackend();
    const [a] = await withFiles(m, ["C:/Made/a.csv"]);
    expect(await m.journalKeep(a!, journalPage([]))).toBe(true);
    expect(await m.journalList()).toHaveLength(1);
    await m.journalClearAll();
    expect(await m.journalList()).toHaveLength(0);
    expect(await m.journalRestore(a!)).toBeNull();
  });
  it("a tab with unsaved changes keeps nothing", async () => {
    const m = new MockBackend();
    const [a] = await withFiles(m, ["C:/Made/a.csv"]);
    (m as unknown as { docs: Map<number, { info: { modified: boolean } }> }).docs.get(a!)!.info.modified = true;
    expect(await m.journalKeep(a!, journalPage([]))).toBe(false);
  });
  it("restore remaps checkpoint ids by the steps the app gives", async () => {
    const m = new MockBackend();
    const [a] = await withFiles(m, ["C:/Made/a.csv"]);
    await m.journalKeep(a!, journalPage([{ id: 3, name: "Before dedupe" }, { id: 9, name: "Other" }]));
    const r = (await m.journalRestore(a!))!;
    expect(remapCheckpoints(r.page, r.steps)).toEqual([[103, "Before dedupe"], [109, "Other"]]);
    // A checkpoint the app did not carry over is dropped.
    expect(remapCheckpoints(r.page, [[3, 7]])).toEqual([[7, "Before dedupe"]]);
    expect(remapCheckpoints(null, [])).toEqual([]);
  });
  it("says why a restore failed", async () => {
    const m = new MockBackend();
    const [a] = await withFiles(m, ["C:/Made/a.csv"]);
    m.journalFail = "The kept undo history could not be read.";
    await expect(m.journalRestore(a!)).rejects.toMatchObject({ kind: "journal" });
  });
  it("lists and deletes kept history, and notes show once", async () => {
    const m = new MockBackend();
    const [a] = await withFiles(m, ["C:/Made/a.csv"]);
    await m.journalKeep(a!, null);
    const [k] = await m.journalList();
    expect(k).toMatchObject({ name: "a.csv", folder: "Made" });
    await m.journalDelete(k!.id);
    expect(await m.journalList()).toHaveLength(0);
    m.journalLines = ["2 files' undo history was not kept at the last quit."];
    expect(await m.journalNotes()).toHaveLength(1);
    expect(await m.journalNotes()).toHaveLength(0);
  });
});

describe("titles of a tab never shown", () => {
  it("placeholder titles are replaced by the fetched title row", async () => {
    const m = new MockBackend();
    const d = await m.newDocument();
    await m.dataOp(d.id, { op: "paste", spec: { row: 0, col: 0, op: "none", skip_blanks: false, transpose: false }, text: "id\tcity\tamount\r\n1\tA\t5" });
    const cols = Array.from({ length: 3 }, (_, i) => ({ title: `Column ${i + 1}` }));
    expect(needsTitles(cols)).toBe(true);
    const names = await m.firstRowNames(d.id);
    const fixed = fillTitles(cols, names);
    expect(fixed.map((c) => c.title)).toEqual(names.slice(0, 3));
    expect(needsTitles(fixed)).toBe(false);
    // Titles already known are left alone; blank names keep the placeholder.
    expect(fillTitles([{ title: "id" }, { title: "Column 2" }], ["x", ""]).map((c) => c.title)).toEqual(["id", "Column 2"]);
    expect(needsTitles([{ title: "id" }])).toBe(false);
  });
});

describe("shouldAskSessionOnQuit", () => {
  const base = { pref: true, secondWindow: false, keepable: 4, autoUpdate: false, sameAsSession: false };
  it("asks at 4 keepable tabs, not at 3", () => {
    expect(shouldAskSessionOnQuit(base)).toBe(true);
    expect(shouldAskSessionOnQuit({ ...base, keepable: 3 })).toBe(false);
  });
  it("does not ask with the pref off, an auto-updating session or the second window", () => {
    expect(shouldAskSessionOnQuit({ ...base, pref: false })).toBe(false);
    expect(shouldAskSessionOnQuit({ ...base, autoUpdate: true })).toBe(false);
    expect(shouldAskSessionOnQuit({ ...base, secondWindow: true })).toBe(false);
  });
  it("skips when the session holds the same files, asks otherwise", () => {
    expect(shouldAskSessionOnQuit({ ...base, sameAsSession: true })).toBe(false);
    expect(shouldAskSessionOnQuit({ ...base, sameAsSession: false })).toBe(true);
  });
  it("defaults the pref on and parses it", () => {
    expect(parsePrefs("{}").askSessionOnQuit).toBe(true);
    expect(parsePrefs(JSON.stringify({ askSessionOnQuit: false })).askSessionOnQuit).toBe(false);
  });
});
