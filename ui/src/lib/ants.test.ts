import { describe, expect, it } from "vitest";
import { ANTS_DASH, antsRect, nextStep } from "./ants";
import { Tab } from "./tab.svelte";
import type { DocInfo } from "./backend";

const clip = { x: 50, y: 30, w: 500, h: 300 };

describe("copy outline geometry", () => {
  it("sits 1 px outside the block's cell edges (on the grid line, apart from the selection frame)", () => {
    expect(antsRect({ x: 100, y: 60, w: 80, h: 22 }, clip, false, false)).toEqual({ x: 99, y: 59, w: 82, h: 24 });
  });

  it("a side on the cell area's edge is drawn just inside it", () => {
    const r = antsRect({ x: 50, y: 30, w: 80, h: 22 }, clip, false, false)!;
    expect(r.x).toBe(51);
    expect(r.y).toBe(31);
  });

  it("a block running on past the view leaves those sides open (pushed out of the clip)", () => {
    const r = antsRect({ x: 400, y: 200, w: 300, h: 300 }, clip, false, false)!;
    expect(r.x + r.w).toBeGreaterThan(clip.x + clip.w);
    expect(r.y + r.h).toBeGreaterThan(clip.y + clip.h);
    const s = antsRect({ x: 50, y: 30, w: 100, h: 50 }, clip, true, true)!;
    expect(s.x).toBeLessThan(clip.x);
    expect(s.y).toBeLessThan(clip.y);
    expect(s.x + s.w).toBe(151);
  });

  it("nothing when the block is off screen", () => {
    expect(antsRect({ x: 600, y: 60, w: 80, h: 22 }, clip, false, false)).toBeNull();
    expect(antsRect({ x: 100, y: 0, w: 80, h: 30 }, clip, false, false)).toBeNull();
    expect(antsRect({ x: 100, y: 60, w: 0, h: 22 }, clip, false, false)).toBeNull();
  });

  it("follows the cell edges within 1 px wherever the block is scrolled to", () => {
    for (let dx = -40; dx <= 40; dx += 7) {
      for (let dy = -20; dy <= 20; dy += 5) {
        const b = { x: 200 + dx, y: 120 + dy, w: 64, h: 22 };
        const r = antsRect(b, clip, false, false)!;
        expect(Math.abs(r.x - b.x)).toBeLessThanOrEqual(1);
        expect(Math.abs(r.y - b.y)).toBeLessThanOrEqual(1);
        expect(Math.abs(r.x + r.w - (b.x + b.w))).toBeLessThanOrEqual(1);
        expect(Math.abs(r.y + r.h - (b.y + b.h))).toBeLessThanOrEqual(1);
      }
    }
  });

  it("steps one pixel at a time round the dash and gap", () => {
    let s = 0;
    const seen = new Set<number>();
    for (let i = 0; i < 40; i++) {
      seen.add(s);
      s = nextStep(s);
    }
    expect(seen.size).toBe(ANTS_DASH * 2);
    expect(nextStep(ANTS_DASH * 2 - 1)).toBe(0);
  });
});

const info = (pos: number, seq: number, over: Partial<DocInfo> = {}): DocInfo =>
  ({ id: 1, rows: 10, cols: 5, total_rows: 10, history_pos: pos, has_filter: false, filtered: false, hidden_rows: 0, seq, ...over }) as unknown as DocInfo;
const rect = { row: 1, col: 1, rows: 2, cols: 2 };

describe("when the copy outline stays", () => {
  it("a paste of the tab's own copy keeps it (it can be pasted again)", () => {
    const t = new Tab(info(0, 1), 100);
    t.copied = { ...rect };
    t.keepCopied = true;
    t.update(info(1, 2), true);
    expect(t.copied).toEqual(rect);
    expect(t.keepCopied).toBe(false); // one use
    // The next change clears it.
    t.update(info(2, 3), true);
    expect(t.copied).toBeNull();
  });

  it("any other change clears it", () => {
    const t = new Tab(info(0, 1), 100);
    t.copied = { ...rect };
    t.update(info(1, 2), true);
    expect(t.copied).toBeNull();
  });

  it("a paste that adds rows, or changes the filter or hidden rows, clears it", () => {
    for (const over of [{ rows: 12 }, { has_filter: true }, { hidden_rows: 3 }] as Partial<DocInfo>[]) {
      const t = new Tab(info(0, 1), 100);
      t.copied = { ...rect };
      t.keepCopied = true;
      t.update(info(1, 2, over), true);
      expect(t.copied).toBeNull();
    }
  });

  it("Undo of the paste clears it", () => {
    const t = new Tab(info(0, 1), 100);
    t.update(info(1, 2), true);
    t.copied = { ...rect };
    t.keepCopied = true;
    t.update(info(2, 3), true); // the paste
    expect(t.copied).toEqual(rect);
    t.update(info(1, 4), true); // Undo
    expect(t.copied).toBeNull();
  });

  it("a pending cut never survives, even when the flag is set", () => {
    const t = new Tab(info(0, 1), 100);
    t.cut = { kind: "cells", rect: { ...rect }, pos: 0, clip: "a", inside: false };
    t.keepCopied = true;
    t.update(info(1, 2), true);
    expect(t.cut).toBeNull();
  });
});
