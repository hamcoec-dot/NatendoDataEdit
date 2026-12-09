import { afterEach, describe, expect, it, vi } from "vitest";
import { backend } from "./backend";
import { columnPreview, columnTest, hideRanges, PREVIEW_WAIT, type Preview } from "./colfilter";
import { Columns } from "./columns";
import { emptyForm } from "./filters";
import { Tab } from "./tab.svelte";
import type { DocInfo } from "./backend";

const hidden = (c: Columns) => c.hiddenList();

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

describe("the mock's column filter", () => {
  const fin = { format: null, part: 0, raw_dates: false, record: "" };

  it("looks at names or values, leaving the title row out", async () => {
    const csv = ["name,city,note", "ann,Testville,", "bob,Testville,"].join(String.fromCharCode(10));
    const doc = (await backend().importFinish((await backend().importText(csv)).id, fin)).id;
    const ask = async (look: "name" | "values" | "not_empty" | "varied", text = "") => {
      const test = columnTest(look, false, { ...emptyForm(), a: text }, null, false);
      if (typeof test === "string") throw new Error(test);
      return (await backend().columnsMatching(doc, { test, keep_first: true })).slice(0, 3);
    };
    expect(await ask("name", "it")).toEqual([false, true, false]);
    expect(await ask("values", "it")).toEqual([false, false, false]);
    expect(await ask("values", "ville")).toEqual([false, true, false]);
    expect(await ask("not_empty")).toEqual([true, true, false]);
    expect(await ask("varied")).toEqual([true, false, false]);
  });
});

describe("the dialog's count preview", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("waits, says counting, and counts only the last choice", async () => {
    vi.useFakeTimers();
    const ask = vi.spyOn(backend(), "columnsMatching").mockResolvedValue([true, false, true]);
    const seen: Preview[] = [];
    const p = columnPreview(1, (x) => seen.push(x));
    p.ask({ test: { type: "not_empty" }, keep_first: true });
    p.ask({ test: { type: "varied" }, keep_first: true });
    await vi.advanceTimersByTimeAsync(PREVIEW_WAIT - 1);
    expect(ask).not.toHaveBeenCalled();
    expect(seen.at(-1)).toEqual({ state: "counting" });
    await vi.advanceTimersByTimeAsync(1);
    expect(ask).toHaveBeenCalledTimes(1);
    expect(seen.at(-1)).toMatchObject({ state: "done", count: 2, query: { test: { type: "varied" } } });
  });

  it("cancels the count still running and ignores its answer", async () => {
    vi.useFakeTimers();
    let first!: (m: boolean[]) => void;
    vi.spyOn(backend(), "columnsMatching")
      .mockImplementationOnce(() => new Promise((r) => (first = r)))
      .mockResolvedValue([true]);
    const cancel = vi.spyOn(backend(), "cancelJob").mockResolvedValue();
    const seen: Preview[] = [];
    const p = columnPreview(1, (x) => seen.push(x));
    p.ask({ test: { type: "not_empty" }, keep_first: true });
    await vi.advanceTimersByTimeAsync(PREVIEW_WAIT);
    p.ask({ test: { type: "varied" }, keep_first: true });
    expect(cancel).toHaveBeenCalledWith(1, "Filtering columns");
    await vi.advanceTimersByTimeAsync(PREVIEW_WAIT);
    first([false, false]);
    await vi.advanceTimersByTimeAsync(0);
    expect(seen.filter((x) => x.state === "done")).toEqual([expect.objectContaining({ count: 1 })]);
  });

  it("says what is missing instead of counting", () => {
    const seen: Preview[] = [];
    const missing = columnTest("values", false, { ...emptyForm(), kind: "number", op: "gt" }, null, false);
    columnPreview(1, (x) => seen.push(x)).ask(missing as string);
    expect(seen).toEqual([{ state: "error", message: "Enter a number." }]);
  });
});
