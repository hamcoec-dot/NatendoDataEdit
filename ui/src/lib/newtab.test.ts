import { describe, expect, it } from "vitest";
import { apartTitles, newTabName, nothingWords } from "./newtab";
import { MockBackend } from "./mock";

describe("a result in a new tab", () => {
  it("is named after the file, never twice", () => {
    expect(newTabName("people.csv", "join", [])).toBe("people (joined)");
    expect(newTabName("people.csv", "join", ["People (joined)"])).toBe("people (joined 2)");
  });

  it("keeps same-named columns apart", () => {
    expect(apartTitles(["id", "City"], ["city", "city", "score"])).toEqual(["city (other)", "city (other 2)", "score"]);
  });

  it("says why there is no tab", () => {
    expect(nothingWords("remove_duplicates")).toBe("No duplicates found, so no new tab was made.");
  });

  it("the stand-in joins into a new tab and leaves both files alone", async () => {
    const m = new MockBackend();
    // The stand-in's own helpers make and read a table.
    const inner = m as unknown as { fromRows(n: string, r: string[][]): { id: number }; get(id: number): unknown; table(d: unknown): string[][] };
    const rows = (id: number) => inner.table(inner.get(id));
    const a = inner.fromRows("a", [["id", "city"], ["1", "Ames"], ["2", "Bly"]]).id;
    const b = inner.fromRows("b", [["id", "City", "score"], ["1", "North", "10"]]).id;
    const out = await m.dataOpNewTab(
      a,
      "a (joined)",
      { op: "join", other: b, list: null, spec: { keys: [0], other_keys: [0], columns: [1, 2], keep_first: true, other_header: true, match_case: false, trim: true, add_unmatched: false, write: "new", targets: [], keep_rows: "all", repeats: "first", separator: "; ", not_found: "", place: "end", prefix: "", loose: false, key_match: "exact" } },
      [1],
    );
    expect(out.info?.name).toBe("a (joined)");
    expect(rows(out.info!.id)).toEqual([
      ["city", "City (other)", "score"],
      ["Ames", "North", "10"],
      ["Bly", "", ""],
    ]);
    expect(rows(a)).toEqual([
      ["id", "city"],
      ["1", "Ames"],
      ["2", "Bly"],
    ]);
  });
});
