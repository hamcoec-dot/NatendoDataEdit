import appSource from "../App.svelte?raw";
import gridSource from "./Grid.svelte?raw";
import { describe, expect, it } from "vitest";
import { runCleaner } from "./clean";
import { htmlCell } from "./cliphtml";
import { defaultFormat, formatCell, formatSteps, leftNote, type DisplayFormat } from "./m9";
import { dayFirstCol } from "./readers";

// Bug hunt 0.8.0 #2: 03/12/2026 is 3 December in a Date (day first) column.
const iso: DisplayFormat = { ...defaultFormat("date"), date: "iso" };
const stamp: DisplayFormat = { ...defaultFormat("datetime"), date: "iso" };
const code: DisplayFormat = { ...defaultFormat("custom"), code: "yyyy-mm-dd" };
const write = (f: DisplayFormat, v: string, dayFirst: boolean) => runCleaner({ version: 1, name: "", steps: formatSteps(f) }, v, 0, dayFirst);

describe("date display formats in a day-first column", () => {
  it.each([iso, stamp, code])("shows and writes day first (%#)", (f) => {
    for (const [cell, want] of [["03/12/2026", "2026-12-03"], ["13/12/2026", "2026-12-13"]] as const) {
      expect(formatCell(cell, f, true)).toBe(want);
      expect(write(f, cell, true)).toBe(want);
      expect(htmlCell(cell, f, false, true).shown).toBe(want);
    }
  });
  it("leaves a date that only reads month first as typed, on screen and in the file", () => {
    for (const f of [iso, stamp, code]) {
      expect(formatCell("12/31/2026", f, true)).toBe("12/31/2026");
      expect(write(f, "12/31/2026", true)).toBe("12/31/2026");
    }
  });
  it("keeps month-first columns as they were", () => {
    expect(formatCell("03/12/2026", iso)).toBe("2026-03-12");
    expect(write(iso, "03/12/2026", false)).toBe("2026-03-12");
    expect(formatCell("13/12/2026", iso)).toBe("13/12/2026");
    expect(write(iso, "13/12/2026", false)).toBe("13/12/2026");
  });
  it("knows which columns are day first", () => {
    const typed = [[0, { date: "dmy" }], [1, { date: "mdy" }]] as const;
    expect(dayFirstCol(typed, 0)).toBe(true);
    expect(dayFirstCol(typed, 1)).toBe(false);
    expect(dayFirstCol(typed, 2)).toBe(false);
  });
  it("says how many cells were left, with one example", () => {
    expect(leftNote({ left: 3, other_order: 3, other_example: "12/31/2026" }, true)).toBe(" 3 cells look month-first (e.g. 12/31/2026) and were left as typed.");
    expect(leftNote({ left: 3, other_order: 1, other_example: "13/12/2026" }, false)).toBe(" 1 cell looks day-first (e.g. 13/12/2026) and was left as typed. 2 cells were left as they were (not a number or date).");
    expect(leftNote({ left: 0 }, false)).toBe("");
  });
  it("names unread date forms and dropped times", () => {
    expect(leftNote({ left: 2, other_form: 2, form_example: "Mar 3, 2026" }, false)).toBe(" 2 cells were left as typed (a date form this format doesn't read, e.g. Mar 3, 2026). Clean \u203a Dates converts those.");
    expect(leftNote({ left: 0, time_dropped: 1 }, false)).toBe(" 1 cell had a time, which was not written (use Date and time to keep it).");
  });
  it("sends the day order when writing, and the grid looks it up per column, not per cell", () => {
    expect(appSource).toContain('read: dayFirst ? { ...READ, date_order: "dmy" as const } : READ');
    expect(gridSource).toContain("const dayFirst = !!fmt && dayFirstCol(tab.info.typed, c);");
  });
});
