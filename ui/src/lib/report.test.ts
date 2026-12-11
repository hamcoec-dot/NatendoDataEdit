import { describe, expect, it } from "vitest";
import { contractRows, openedWords, relationRows, reportName, xrayAllColumns } from "./report";
import { MockBackend } from "./mock";
import { offersEncryption } from "./encryptedCopy";

describe("Open as a new tab on a report", () => {
  it("names the tab after the file and the report", () => {
    expect(reportName("people.csv", "problems", [])).toBe("people (problems)");
    expect(reportName("people.csv", "problems", ["People (Problems)"])).toBe("people (problems 2)");
  });

  it("says when only part of the list is there", () => {
    const info = { name: "p (x)" } as never;
    expect(openedWords({ info, rows: 1, total: 1 })).toContain(": 1 line (");
    expect(openedWords({ info, rows: 1000, total: 2500 })).toContain("the first 1,000 of 2,500 lines");
  });

  it("counts the relationships past those listed", () => {
    const f = { kind: "depends", a: 0, b: 1, there: { coverage: 4, agreeing: 4, values: 2, broken_values: 0, percent: 100 }, back: null, exact: true, few_rows: false, few_per_value: false };
    const r = { findings: [f], found: 700, left_out: [], mostly_one: [], rows: 4, sampled: 4, unchecked: 0 };
    const ask = relationRows(3, r as never, (c) => ["zip", "city"][c]!);
    expect(ask.from).toEqual([3]);
    expect(ask.total).toBe(700);
    expect(ask.rows[0]!.slice(0, 4)).toEqual(["zip", "city", "settles", "100.0%"]);
  });

  it("lists what a contract found", () => {
    const ask = contractRows(2, { contract: "c", rows: 5, row_range: null, rows_out: false, renamed: [], missing: ["phone"], added: [], moved: [], columns: [], rules: [{ check: 0, name: "id filled", failing: 2 }], not_run: [], table: [], drifted: true });
    expect(ask.rows).toEqual([
      ["Columns", "phone", "missing", ""],
      ["Checks", "", "rows break id filled", "2"],
      ["Rows", "", "data rows", "5"],
    ]);
  });

  it("asks X-ray again in groups when only the worst columns were listed", async () => {
    const col = (c: number) => ({ col: c, cells: c + 1, kinds: [["tab", c + 1]] as [string, number][] });
    const first = { looked: 9, cells: 9, rows: 9, kinds: [], columns: [col(4), col(3)], columns_total: 5 };
    const asked: number[][] = [];
    const all = await xrayAllColumns(first, [], 5, async (cols) => {
      asked.push(cols);
      return { ...first, columns: cols.map(col) };
    });
    expect(asked).toEqual([[0, 1], [2, 3], [4]]);
    expect(all.map((c) => c.col)).toEqual([4, 3, 2, 1, 0]);
  });

  it("the preview makes a private list from a private tab and leaves the source", async () => {
    const m = new MockBackend();
    const src = m.mockFileTab("made-up.csv", [["a"], ["1"]]);
    await m.setPrivate(src.id, false, true);
    const r = await m.reportTab("t (x)", { kind: "rows", from: [src.id], columns: ["a"], rows: [["=1+1"]], total: 3 });
    expect(r.info.name).toBe("t (x) (first 1 of 3)");
    expect((await m.privateState(r.info.id)).file).toBe(true);
    expect((await m.cellText(r.info.id, 1, 0)).text).toBe("=1+1");
  });
});

describe("a result tab of an encrypted file", () => {
  const app = Object.values(import.meta.glob("../App.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>)[0]!;

  const kinds: [string, (m: MockBackend, a: number) => Promise<{ id: number }>][] = [
    ["counts", (m, a) => m.newTable(a, { op: "counts", spec: { cols: [0], keep_first: true } })],
    ["unpivot", (m, a) => m.newTable(a, { op: "unpivot", spec: { ids: [0], values: [1], name_title: "", value_title: "", skip_blanks: false, keep_first: true } })],
    ["disk compare", async (m, a) => (await m.diskCompare(a))[1]],
    ["duplicate", (m, a) => m.duplicateDoc(a, "copy")],
    ["selection", (m, a) => m.copySelectionDoc(a, [[1, 1]], [0], true)],
    ["hidden cells", (m, a) => m.copyPartDoc(a, [[0, 5]], { title: "", hidden_rows: false, cols: [0] }, true)],
    ["report", async (m, a) => (await m.reportTab("t (x)", { kind: "rows", from: [a], columns: ["a"], rows: [["1"]], total: 1 })).info],
  ];

  it.each(kinds)("%s: offers encryption and is private only when its source is encrypted", async (_, make) => {
    for (const sealed of [false, true]) {
      const m = new MockBackend();
      const src = m.mockFileTab("made-up.csv", [["a", "b"], ["1", "2"]]);
      if (sealed) m.encryptedFrom.set(src.id, "C:/made-up.ndenc");
      const made = await make(m, src.id);
      // The tab as the window first has it: nothing has told it yet.
      const tab = { id: made.id, encryptedCopy: false };
      expect(await offersEncryption(m, tab)).toBe(sealed);
      expect(tab.encryptedCopy).toBe(sealed);
      expect((await m.privateState(made.id)).file).toBe(sealed);
    }
  });

  it("asks when the app cannot answer", async () => {
    const tab = { id: 1, encryptedCopy: false };
    expect(await offersEncryption({ encryptedCopy: () => Promise.reject(new Error("no answer")) }, tab)).toBe(true);
    expect(app).not.toContain("encryptedCopy(nt.id).catch(() => false)");
    expect(app).not.toMatch(/\.encryptedCopy\([^)]*\)\.catch\(\(\) => false\)/);
  });

  it("marks the tab for a paste into any text box, before the grid paste's early return", () => {
    const body = app.slice(app.indexOf("function onPaste("));
    const mark = body.indexOf("if (tab && inTextField(e.target)) void clipPasting(tab.id)");
    // Every paste goes through clipmark, which waits for a copy still being told.
    expect(app).not.toContain("backend().clipPasting");
    expect(mark).toBeGreaterThan(0);
    expect(mark).toBeLessThan(body.indexOf("if (dialog "));
    // Paste special reads the clipboard itself.
    expect(app).toMatch(/kind === "paste_special"\) \{[^{}]*?await clipPasting\(tab\.id\)/);
  });

  it("is asked about by Save itself, whatever opened the tab", () => {
    expect(app).toContain("if (origin || (await offersEncryption(backend(), t))) {");
  });
});
