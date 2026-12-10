import { afterEach, describe, expect, it, vi } from "vitest";
import { backend, type ColumnFill, type DocInfo } from "./backend";
import {
  columnLabels,
  columnTest,
  conditionChoices,
  countColumns,
  countsReleased,
  hideRanges,
  searchColumns,
  tickColumns,
  ticksToApply,
  type LookAt,
} from "./colfilter";
import { Columns } from "./columns";
import { emptyForm } from "./filters";
import { Tab } from "./tab.svelte";

const hidden = (c: Columns) => c.hiddenList();

describe("what OK does with the ticks", () => {
  /** Apply as the app does: ticks as the menu opened them, then `change`. */
  function run(c: Columns, change: (u: Set<number>) => Set<number>, search = "", names = ["name", "city", "zip", "note"]) {
    const hand = new Set(c.hiddenList().filter((x) => !c.filtered.has(x)));
    const found = search ? searchColumns(columnLabels(names.length, names), search) : null;
    const r = ticksToApply(names.length, change(new Set(c.hiddenList())), hand, found);
    if (typeof r !== "string") c.setFiltered(hideRanges(r.matches), r.show);
    return r;
  }

  it("takes an unticked showing column into the filter set", () => {
    const c = new Columns(4, 100);
    run(c, (u) => tickColumns(u, [1], false));
    expect([...c.filtered]).toEqual([1]);
    expect(hidden(c)).toEqual([1]);
  });

  it("leaves a hand-hidden column left unticked hidden by hand, and Clear does not show it", () => {
    const c = new Columns(4, 100);
    c.setWidth(2, 0);
    run(c, (u) => tickColumns(u, [0], false));
    expect([...c.filtered]).toEqual([0]);
    expect(hidden(c)).toEqual([0, 2]);
    c.setFiltered([]);
    expect(hidden(c)).toEqual([2]);
  });

  it("shows a ticked hand-hidden column, which leaves the hand set", () => {
    const c = new Columns(4, 100);
    c.setWidth(2, 150);
    c.setWidth(2, 0);
    run(c, (u) => tickColumns(u, [2], true));
    expect(hidden(c)).toEqual([]);
    expect(c.width(2)).toBe(150);
    expect(c.filtered.size).toBe(0);
  });

  it("with a search keeps only the ticked matches; hand-hidden others stay so", () => {
    const c = new Columns(4, 100);
    c.setWidth(3, 0);
    run(c, (u) => u, "i");
    // "i" finds city and zip.
    expect([...c.filtered]).toEqual([0]);
    expect(hidden(c)).toEqual([0, 3]);
  });

  it("refuses with nothing ticked, and changes nothing", () => {
    const c = new Columns(4, 100);
    expect(run(c, (u) => tickColumns(u, [0, 1, 2, 3], false))).toBe("Tick at least one column.");
    expect(run(c, (u) => u, "no such column")).toBe("Tick at least one column.");
    expect(hidden(c)).toEqual([]);
  });
});

describe("the list's names and search", () => {
  it("adds the letter to names used twice, and names blank titles by letter", () => {
    expect(columnLabels(4, ["City", "name", "city", ""]).map((c) => c.label)).toEqual(["City (A)", "name", "city (C)", "Column D"]);
    expect(columnLabels(2, null).map((c) => c.label)).toEqual(["A", "B"]);
  });

  it("finds by part of the name or the exact letter", () => {
    const all = columnLabels(3, ["name", "city", "zip"]);
    expect(searchColumns(all, "IT").map((c) => c.col)).toEqual([1]);
    expect(searchColumns(all, "c").map((c) => c.col)).toEqual([1, 2]);
    expect(searchColumns(all, " ")).toBe(all);
  });

  it("Select all covers every column of 16,384, listed or not, quickly", () => {
    const t = performance.now();
    const all = columnLabels(
      16_384,
      Array.from({ length: 16_384 }, (_, c) => `field ${c}`),
    );
    const found = searchColumns(all, "field 1");
    const off = tickColumns(
      new Set(),
      all.map((c) => c.col),
      false,
    );
    expect(off.size).toBe(16_384);
    const some = tickColumns(
      off,
      found.map((c) => c.col),
      true,
    );
    expect(some.size).toBe(16_384 - found.length);
    const r = ticksToApply(16_384, some, new Set(), null);
    expect(typeof r === "string" ? 0 : r.matches.filter(Boolean).length).toBe(found.length);
    expect(performance.now() - t).toBeLessThan(500);
  });

  it("opens the Condition tab again as it was run", () => {
    const test = columnTest("every", { ...emptyForm(), a: "x" }, null, false);
    if (typeof test === "string") throw new Error(test);
    expect(conditionChoices({ test, keep_first: true })).toMatchObject({ look: "every", first: { a: "x" }, second: null });
    expect(conditionChoices(null)).toBeNull();
    expect(columnTest("any", { ...emptyForm(), kind: "number", op: "gt" }, null, false)).toBe("Enter a number.");
  });
});

describe("the columns Filter columns hid", () => {
  it("are told apart from columns hidden by hand, and only they come back", () => {
    const c = new Columns(8, 100);
    c.setWidth(1, 0);
    c.setWidth(2, 150);
    c.setFiltered([[0, 3]]);
    expect(hidden(c)).toEqual([0, 1, 2]);
    expect([...c.filtered]).toEqual([0, 2]);
    c.setFiltered([]);
    expect(hidden(c)).toEqual([1]);
    expect(c.width(2)).toBe(150);
  });

  it("follow columns being put in, taken out and moved", () => {
    const c = new Columns(8, 100);
    c.setFiltered([[2, 4]]);
    c.shift(0, 2);
    expect([...c.filtered]).toEqual([4, 5]);
    c.shift(4, -1);
    expect([...c.filtered]).toEqual([4]);
    c.move(4, 1, 0);
    expect([...c.filtered]).toEqual([0]);
    expect(hidden(c)).toEqual([0]);
  });

  it("leave the set when shown by hand", () => {
    const c = new Columns(8, 100);
    c.setFiltered([[0, 4]]);
    c.showRange(0, 1);
    c.setWidth(1, 80);
    c.setWidths([[2, 90]]);
    expect([...c.filtered]).toEqual([3]);
    c.showAll();
    expect(c.filtered.size).toBe(0);
  });

  it("give the cursor the nearest column that shows", () => {
    const c = new Columns(6, 100);
    c.setFiltered([[1, 5]]);
    expect([0, 1, 2, 3, 4].map((x) => c.nearestVisible(x))).toEqual([0, 0, 0, 5, 5]);
    c.setFiltered([[0, 6]]);
    expect(c.nearestVisible(2)).toBe(-1);
  });

  it("are hidden by ranges, 16,384 of them at once", () => {
    expect(hideRanges([false, false, true, false])).toEqual([
      [0, 2],
      [3, 4],
    ]);
    const c = new Columns(16_384, 100);
    const t = performance.now();
    c.setFiltered([[1, 16_384]]);
    c.setFiltered([]);
    expect(performance.now() - t).toBeLessThan(2000);
    expect(c.hiddenCount()).toBe(0);
  });
});

describe("the column filter and Undo", () => {
  const info = (pos: number, cols = 5): DocInfo => ({ id: 1, rows: 10, cols, total_rows: 10, history_pos: pos, has_filter: false, filtered: false }) as unknown as DocInfo;
  const apply = (t: Tab, ranges: [number, number][]) => {
    t.recordView();
    t.columns.setFiltered(ranges);
    t.baseline();
  };

  it("is no step of its own, and stays when an earlier edit is undone", () => {
    const t = new Tab(info(0), 100);
    t.update(info(1), true);
    t.recordView();
    apply(t, [[1, 3]]);
    t.recordView();
    expect(t.lookSteps).toEqual([]);
    t.update(info(0), true);
    t.restoreView(t.stepViews.get(1)!.before, true);
    expect(t.columns.hiddenList()).toEqual([1, 2]);
    expect([...t.columns.filtered]).toEqual([1, 2]);
  });

  it("comes back with a hidden column that Undo brings back", () => {
    const t = new Tab(info(0), 100);
    apply(t, [[1, 3]]);
    // Delete hidden columns.
    t.update(info(1, 3), true);
    t.columns.showAll();
    t.recordView();
    t.update(info(0, 5), true);
    t.restoreView(t.stepViews.get(1)!.before, true);
    expect([...t.columns.filtered]).toEqual([1, 2]);
    expect(t.columns.hiddenList()).toEqual([1, 2]);
  });
});

describe("the mock's column filter and counts", () => {
  const fin = { format: null, part: 0, raw_dates: false, record: "" };

  it("looks at names or values, leaving the title row out", async () => {
    const csv = ["name,city,note", "ann,Testville,", "bob,Testville,"].join(String.fromCharCode(10));
    const doc = (await backend().importFinish((await backend().importText(csv)).id, fin)).id;
    const ask = async (look: LookAt, text: string) => {
      const test = columnTest(look, { ...emptyForm(), a: text }, null, false);
      if (typeof test === "string") throw new Error(test);
      return (await backend().columnsMatching(doc, { test, keep_first: true })).slice(0, 3);
    };
    expect(await ask("name", "it")).toEqual([false, true, false]);
    expect(await ask("any", "it")).toEqual([false, false, false]);
    expect(await ask("any", "ville")).toEqual([false, true, false]);
    const fill = await backend().columnFillCounts(doc, true);
    expect(fill.filled.slice(0, 3)).toEqual([2, 2, 0]);
    expect(fill.one_value.slice(0, 3)).toEqual([false, true, true]);
  });
});

describe("the list's counts", () => {
  afterEach(() => vi.restoreAllMocks());

  it("are cancelled on close, their answer ignored, and the next count waits", async () => {
    let end!: (c: ColumnFill) => void;
    const one: ColumnFill = { filled: [1], one_value: [true] };
    const ask = vi
      .spyOn(backend(), "columnFillCounts")
      .mockImplementationOnce(() => new Promise((r) => (end = r)))
      .mockResolvedValue(one);
    const cancel = vi.spyOn(backend(), "cancelJob").mockResolvedValue();
    const seen: ColumnFill[] = [];
    const stop = countColumns(1, true, (c) => seen.push(c), () => {});
    await new Promise((r) => setTimeout(r));
    stop();
    expect(cancel).toHaveBeenCalledWith(1, "Counting columns");
    countColumns(1, true, (c) => seen.push(c), () => {});
    await new Promise((r) => setTimeout(r));
    expect(ask).toHaveBeenCalledTimes(1);
    end({ filled: [9], one_value: [false] });
    await countsReleased();
    expect(seen).toEqual([one]);
  });
});
