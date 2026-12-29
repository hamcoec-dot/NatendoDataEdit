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
    expect(out.added_header).toBe(false);
  });

  it("the stand-in adds a header row when joining headerless to headered", async () => {
    const m = new MockBackend();
    const inner = m as unknown as { fromRows(n: string, r: string[][]): { id: number }; get(id: number): unknown; table(d: unknown): string[][] };
    const rows = (id: number) => inner.table(inner.get(id));
    const a = inner.fromRows("a", [["1", "Ames"], ["2", "Bly"]]).id;
    const b = inner.fromRows("b", [["id", "Column 1", "", "score"], ["1", "North", "x", "10"]]).id;
    const baseSpec = {
      keys: [0],
      other_keys: [0],
      columns: [1, 2, 3],
      keep_first: false,
      other_header: true,
      match_case: false,
      trim: true,
      add_unmatched: false,
      write: "new" as const,
      targets: [],
      keep_rows: "all" as const,
      repeats: "first" as const,
      separator: "; ",
      not_found: "",
      place: "end" as const,
      prefix: "",
      loose: false,
      key_match: "exact" as const,
    };

    const off = await m.dataOpNewTab(a, "no-hdr", { op: "join", other: b, list: null, spec: baseSpec }, [0, 1], false);
    expect(off.added_header).toBe(false);
    expect(rows(off.info!.id)[0]).toEqual(["1", "Ames", "North", "x", "10"]);

    const on = await m.dataOpNewTab(a, "with-hdr", { op: "join", other: b, list: null, spec: baseSpec }, [0, 1], true);
    expect(on.added_header).toBe(true);
    expect(rows(on.info!.id)).toEqual([
      ["Column 1", "Column 2", "Column 1 (other)", "Column 3", "score"],
      ["1", "Ames", "North", "x", "10"],
      ["2", "Bly", "", "", ""],
    ]);

    const onlyTheir = await m.dataOpNewTab(
      a,
      "only-their",
      { op: "join", other: b, list: null, spec: { ...baseSpec, prefix: "r_", columns: [] } },
      [],
      true,
    );
    expect(onlyTheir.added_header).toBe(true);
    expect(rows(onlyTheir.info!.id)).toEqual([
      ["r_Column 1", "r_Column 3", "r_score"],
      ["North", "x", "10"],
      ["", "", ""],
    ]);

    // Source unchanged.
    expect(rows(a)).toEqual([
      ["1", "Ames"],
      ["2", "Bly"],
    ]);
  });
});
