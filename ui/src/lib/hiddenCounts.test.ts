import { describe, expect, it } from "vitest";
import { hiddenCounts } from "./hiddenCounts";

describe("delete hidden rows counts", () => {
  it("counts everything not shown", () => {
    expect(hiddenCounts(11, 6, 2, false, false)).toEqual({ n: 5, byHand: 2 });
  });
  it("keeps a filtered title row out of the total but not out of the hand-hidden rows", () => {
    expect(hiddenCounts(11, 5, 2, true, false)).toEqual({ n: 5, byHand: 2 });
  });
  it("takes a hand-hidden title row off both", () => {
    expect(hiddenCounts(11, 5, 2, true, true)).toEqual({ n: 5, byHand: 1 });
  });
});
