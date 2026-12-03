import appSource from "../App.svelte?raw";
import { describe, expect, it } from "vitest";
import { copiedCols, heldCols, insertOffer, leftOutCols, widenRows, type CopyRec } from "./clipinsert";

// Bug hunt 0.8.0 #1: ID, Name, Secret (hidden), City.
describe("insert copied columns with hidden columns in the copy", () => {
  const titles = ["ID", "Name", "Secret", "City", "Zip", "Note"];

  it("takes the shown columns only", () => {
    expect(copiedCols({ col: 1, cols: 3 }, [2])!.map((c) => titles[c])).toEqual(["Name", "City"]);
  });
  it("handles a hidden column at either edge, and two hidden columns", () => {
    expect(copiedCols({ col: 1, cols: 3 }, [1])).toEqual([2, 3]);
    expect(copiedCols({ col: 1, cols: 3 }, [3])).toEqual([1, 2]);
    expect(copiedCols({ col: 0, cols: 6 }, [2, 4])).toEqual([0, 1, 3, 5]);
  });
  it("stores nothing when no column of the block is hidden", () => {
    expect(copiedCols({ col: 1, cols: 3 }, [0, 5])).toBeNull();
    expect(heldCols({ rect: { row: 0, rows: 1, col: 1, cols: 3 }, cols: null })).toEqual([1, 2, 3]);
    expect(leftOutCols({ rect: { row: 0, rows: 1, col: 1, cols: 3 }, cols: null })).toEqual([]);
  });
  it.each([
    [[2], [["1", "Ann", "Ames"]], [["1", "Ann", "", "Ames"]]],
    [[3], [["1", "Ann", "s"]], [["1", "Ann", "s", ""]]],
    [[0, 2], [["Ann", "Ames"]], [["", "Ann", "", "Ames"]]],
  ])("widens copied rows back around hidden columns %j", (hidden, copied, want) => {
    const rect = { row: 0, rows: 1, col: 0, cols: 4 };
    const cols = copiedCols(rect, hidden)!;
    expect(widenRows(copied, rect, cols)).toEqual(want);
    expect(leftOutCols({ rect, cols })).toEqual(hidden);
  });
  it("offers the number of columns that go in", () => {
    const rec: CopyRec = { from: 1, kind: "cols", rect: { row: 0, rows: 2, col: 1, cols: 3 }, cols: [1, 3], clip: "", pos: 0, header: true, shut: false };
    expect(insertOffer(rec, true)).toEqual({ ok: true, kind: "cols", count: 2 });
  });
  it("builds titles, widths and formats from the list saved at the copy", () => {
    const body = appSource.slice(appSource.indexOf("async function insertCopied()"), appSource.indexOf("Excel's Ctrl++ / Ctrl+-"));
    for (const use of ["heldCols(rec).map((c) => first[c]", "from.map((c) => src.columns.customWidth(c))", "from.map((c) => src.columns.formats.get(c))"]) expect(body).toContain(use);
    expect(body).not.toContain("rec.rect.col + k");
  });
});
