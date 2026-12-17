import { describe, expect, it, vi } from "vitest";
import { clearFindOn, clearFindOnAll, type FindTabState } from "./findClear";

const mk = (id: number): FindTabState => ({
  id,
  findSpec: { text: "x" },
  findCount: 5,
  findHits: new Set(["1:1"]),
  findVersion: 0,
  ghostWant: {},
  ghostCount: {},
  ghosts: new Map([["1:1", {}]]),
  ghostSkip: new Set(["1:1"]),
  ghostVersion: 0,
  onRedraw: vi.fn(),
});

describe("clearFindOnAll", () => {
  it("clears every field on every tab, redraws and stops each count", () => {
    const tabs = [mk(1), mk(2), mk(3)];
    const cancel = vi.fn();
    clearFindOnAll(tabs, cancel);
    for (const t of tabs) {
      expect(t.findSpec).toBeNull();
      expect(t.findCount).toBeNull();
      expect(t.findHits.size).toBe(0);
      expect(t.ghostWant).toBeNull();
      expect(t.ghostCount).toBeNull();
      expect(t.ghosts.size).toBe(0);
      expect(t.ghostSkip.size).toBe(0);
      expect(t.findVersion).toBe(1);
      expect(t.ghostVersion).toBe(1);
      expect(t.onRedraw).toHaveBeenCalledTimes(1);
    }
    expect(cancel.mock.calls.map((c) => c[0])).toEqual([1, 2, 3]);
  });
  it("clearFindOn leaves other tabs alone", () => {
    const a = mk(1), b = mk(2);
    clearFindOn(a, () => {});
    expect(a.findSpec).toBeNull();
    expect(b.findSpec).not.toBeNull();
  });
});
