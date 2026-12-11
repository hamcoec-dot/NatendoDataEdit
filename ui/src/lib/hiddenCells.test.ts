import { describe, expect, it } from "vitest";
import { Columns } from "./columns";
import { cellsName, hiddenPick, whichCells, hiddenSaid, lookFor } from "./hiddenCells";

const cols = [0, 1, 2, 3];
/** Column 1 hidden by hand, column 3 by Filter columns. */
function columns(): Columns {
  const c = new Columns(4, 100);
  c.restore({ defaultWidth: 100, widths: [[0, 150], [1, 0], [3, 0]], hiddenWas: [[1, 220]], formats: [], wraps: [3], filtered: [3] });
  return c;
}
const hidden = new Set(columns().hiddenList());

describe("hidden cells only", () => {
  it("counts columns hidden by hand and by Filter columns", () => {
    expect([...hidden]).toEqual([1, 3]);
  });

  it("with rows and columns hidden takes where they cross", () => {
    const p = hiddenPick(cols, hidden, 2);
    expect(p).toEqual({ hidden_rows: true, cols: [1, 3], nothing: false });
    expect(hiddenSaid(p, hidden)).toBe("The hidden columns of the hidden rows");
  });

  it("with only rows hidden takes them with every column", () => {
    const p = hiddenPick(cols, new Set(), 2);
    expect(p).toEqual({ hidden_rows: true, cols, nothing: false });
    expect(hiddenSaid(p, new Set())).toBe("The hidden rows");
  });

  it("with only columns hidden takes them with every row", () => {
    const p = hiddenPick(cols, hidden, 0);
    expect(p).toEqual({ hidden_rows: false, cols: [1, 3], nothing: false });
    expect(hiddenSaid(p, hidden)).toBe("The hidden columns");
  });

  it("with nothing hidden takes what is shown, and says so", () => {
    const p = hiddenPick([0, 2], hidden, 0);
    expect(p).toEqual({ hidden_rows: false, cols: [0, 2], nothing: true });
    expect(hiddenSaid(p, hidden)).toContain("Nothing is hidden");
  });
});

describe("the new tab", () => {
  it("keeps widths and has nothing hidden", () => {
    const c = new Columns(4, 100);
    c.restore(lookFor(columns().snapshot(), [3, 1, 0]));
    expect(c.hiddenList()).toEqual([]);
    expect([c.width(0), c.width(1), c.width(2)]).toEqual([100, 220, 150]);
    expect([...c.wraps]).toEqual([0]);
  });

  it("is named after the file", () => {
    expect(cellsName("v.csv", "hidden", [])).toBe("v.csv (hidden)");
    expect(cellsName("v.csv", "shown", ["V.csv (shown)"])).toBe("v.csv (shown 2)");
  });
});

describe("Which cells", () => {
  const view = { cols: 3, hidden: [2], rows: 4 };
  it("is the plain command by default", () => {
    expect(whichCells("default", view, true, 5)).toEqual({ ready: true, cells: null, rows: 4, said: "" });
  });
  it("takes the shown columns, or where hidden rows and columns cross", () => {
    expect(whichCells("shown", view, true, 0).cells).toEqual({ title: "", hidden_rows: false, cols: [0, 1] });
    expect(whichCells("hidden", view, true, 5)).toMatchObject({ cells: { hidden_rows: true, cols: [2] }, rows: 6 });
    expect(whichCells("hidden", view, true, 0)).toMatchObject({ cells: { hidden_rows: false, cols: [2] }, rows: 4 });
    expect(whichCells("hidden", { ...view, hidden: [] }, false, 5)).toMatchObject({ cells: { hidden_rows: true, cols: [0, 1, 2] }, rows: 5 });
  });
  it("says when nothing is hidden, and cannot run with every column hidden", () => {
    expect(whichCells("hidden", { ...view, hidden: [] }, true, 0).said).toBe("Nothing is hidden, so this is what is shown.");
    expect(whichCells("shown", { ...view, hidden: [0, 1, 2] }, true, 0).ready).toBe(false);
  });
});
