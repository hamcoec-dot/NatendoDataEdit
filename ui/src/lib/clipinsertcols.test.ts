import appSource from "../App.svelte?raw";
import { describe, expect, it } from "vitest";
import { copiedCols, insertOffer, type CopyRec } from "./clipinsert";

// Bug hunt 0.8.0 #1: ID, Name, Secret (hidden), City.
describe("insert copied columns with hidden columns in the copy", () => {
  const titles = ["ID", "Name", "Secret", "City", "Zip", "Note"];

  it("takes the shown columns only", () => {
    expect(copiedCols({ col: 1, cols: 3 }, [2]).map((c) => titles[c])).toEqual(["Name", "City"]);
  });
  it("handles a hidden column at either edge, and two hidden columns", () => {
    expect(copiedCols({ col: 1, cols: 3 }, [1])).toEqual([2, 3]);
    expect(copiedCols({ col: 1, cols: 3 }, [3])).toEqual([1, 2]);
    expect(copiedCols({ col: 0, cols: 6 }, [2, 4])).toEqual([0, 1, 3, 5]);
  });
  it("offers the number of columns that go in", () => {
    const rec: CopyRec = { from: 1, kind: "cols", rect: { row: 0, rows: 2, col: 1, cols: 3 }, cols: [1, 3], clip: "", pos: 0, header: true, shut: false };
    expect(insertOffer(rec, true)).toEqual({ ok: true, kind: "cols", count: 2 });
  });
  it("builds titles, widths and formats from the list saved at the copy", () => {
    const body = appSource.slice(appSource.indexOf("async function insertCopied()"), appSource.indexOf("Excel's Ctrl++ / Ctrl+-"));
    for (const use of ["rec.cols.map((c) => first[c]", "rec.cols.map((c) => src.columns.customWidth(c))", "rec.cols.map((c) => src.columns.formats.get(c))"]) expect(body).toContain(use);
    expect(body).not.toContain("rec.rect.col + k");
  });
});
