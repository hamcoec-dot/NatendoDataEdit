import { describe, expect, it } from "vitest";
import { buildHtml, escapeHtml, htmlCell, excelKeepsAsNumber } from "./cliphtml";
import { defaultFormat, formatCell, type DisplayFormat } from "./m9";

/** Undo escapeHtml (for the round trip): the entities it writes, and <br> back to a line break. */
const unescape = (s: string) =>
  s
    .replace(/<br>/g, "\n")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, "&");

/** A small seeded random source, so a failure can be run again. */
function rng(seed: number) {
  let x = seed >>> 0;
  return () => {
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    return (x >>> 0) / 2 ** 32;
  };
}
const ALPHABET = ["<", ">", "&", '"', "'", "a", "Z", "0", " ", "\t", "\n", "\r", "\u0000", "\u0007", "\u007f", "\u0085", "é", "日", "😀", ";", "=", "-", "@", "+", "/", "\\"];

describe("escaping (review note 2)", () => {
  it("round-trips any value, with the control characters dropped and no < of its own left", () => {
    const r = rng(20261128);
    for (let n = 0; n < 2000; n++) {
      const len = Math.floor(r() * 24);
      let s = "";
      for (let k = 0; k < len; k++) s += ALPHABET[Math.floor(r() * ALPHABET.length)];
      const e = escapeHtml(s);
      // Only our own <br> tags.
      expect(e.replace(/<br>/g, "")).not.toMatch(/[<>"']/);
      const kept = s.replace(/\r/g, "").replace(/[\u0000-\u0008\u000b-\u001f\u007f\u0080-\u009f]/g, "");
      expect(unescape(e)).toBe(kept);
    }
  });
  it("escapes titles too", () => {
    const h = buildHtml({ titles: ["<b>name</b>", "a&b"], rows: [], formats: [], text: [] });
    expect(h).toContain("&lt;b&gt;name&lt;/b&gt;");
    expect(h).toContain("a&amp;b");
    expect(h).toMatch(/^<!DOCTYPE html><html><head><meta charset="utf-8"><\/head>/);
  });
});

describe("Excel keeps what it is given (review note 1)", () => {
  it("only plain numbers may be numbers", () => {
    for (const s of ["0", "12", "-5", "10.50", "0.25", "123456789012345"]) expect(excelKeepsAsNumber(s)).toBe(true);
    for (const s of ["01234", "1234567890123456", "1-2", "=1+1", "+1", "@a", "-", "1e5", "1,234", " 1", "", "3/4", "-0012"]) expect(excelKeepsAsNumber(s)).toBe(false);
  });
  it("marks every other cell as text, and text or Id columns always", () => {
    const h = buildHtml({ rows: [["01234", "=1+1", "1-2", "42", "9876543210987654", "+7", "@x"]], formats: [], text: [false, false, false, false, false, false, false] });
    const cells = [...h.matchAll(/<td style="([^"]*)">([^<]*)<\/td>/g)].map((m) => [m[2], (m[1] ?? "").includes("mso-number-format:'\\@'")]);
    expect(cells).toEqual([
      ["01234", true],
      ["=1+1", true],
      ["1-2", true],
      ["42", false],
      ["9876543210987654", true],
      ["+7", true],
      ["@x", true],
    ]);
    const id = buildHtml({ rows: [["42"]], formats: [], text: [true] });
    expect(id).toContain("mso-number-format:'\\@'");
  });
  it("a date shown under a date format is text, never re-read by Excel", () => {
    const f: DisplayFormat = { ...defaultFormat("date"), date: "medium" };
    expect(htmlCell("2026-03-14", f, false)).toEqual({ shown: "Mar 14, 2026", number: false });
  });
});

describe("display formats as the grid shows them (review note 8)", () => {
  it("dates, numbers and currency give the grid's words", () => {
    const cases: [string, DisplayFormat][] = [
      ["2026-03-14", { ...defaultFormat("date"), date: "mdy" }],
      ["2026-03-14", { ...defaultFormat("date"), date: "long" }],
      ["1234.5", defaultFormat("number")],
      ["1234.5", defaultFormat("currency")],
      ["0.125", defaultFormat("percent")],
      ["not a number", defaultFormat("currency")],
    ];
    for (const [v, f] of cases) expect(htmlCell(v, f, false).shown).toBe(formatCell(v, f));
    expect(htmlCell("1234.5", defaultFormat("currency"), false).number).toBe(true);
  });
  it("time, date and time and custom formats show as the grid shows them, always as text", () => {
    const cases: [string, DisplayFormat][] = [
      ["13:05", defaultFormat("time")],
      ["2026-03-14 13:05", defaultFormat("datetime")],
      ["1234", { ...defaultFormat("custom"), code: "00000" }],
      ["6155551234", { ...defaultFormat("custom"), code: "000-000-0000" }],
      ["-1234.5", { ...defaultFormat("custom"), code: "#,##0.00;[Red]-#,##0.00" }],
    ];
    for (const [v, f] of cases) {
      const c = htmlCell(v, f, false);
      expect(c.shown).toBe(formatCell(v, f));
      expect(c.number).toBe(false);
    }
    expect(htmlCell("1234", { ...defaultFormat("custom"), code: "00000" }, false).shown).toBe("01234");
  });
});

/** Bug hunt 0.8.0 #5: Excel pasting the table must not drop zeros. */
describe("zeros survive a paste into Excel", () => {
  const cell = (v: string, f?: DisplayFormat) => buildHtml({ rows: [[v]], formats: [f], text: [false] }).match(/<td style="([^"]*)">([^<]*)<\/td>/)!;
  it("an unformatted number with zeros Excel would drop is text", () => {
    for (const v of ["12.50", "10.0", "-0", "-0.0", "0.000"]) expect(cell(v)[1]).toContain("mso-number-format:'\\@'");
    for (const v of ["12.5", "100", "0", "-5", "0.05"]) expect(cell(v)[1]).not.toContain("mso-number-format");
  });
  it("a formatted number stays a number and carries its format", () => {
    const cases: [string, DisplayFormat, string, string][] = [
      ["12.5", defaultFormat("number"), "#,##0.00", "12.50"],
      ["12.5", { ...defaultFormat("number"), thousands: false, decimals: 0 }, "0", "13"],
      ["0.5", { ...defaultFormat("percent"), thousands: false }, "0%", "50%"],
      ["1234.5", defaultFormat("currency"), "&quot;$&quot;#,##0.00", "$1,234.50"],
      ["12.50", { ...defaultFormat("currency"), symbol: "€" }, "&quot;€&quot;#,##0.00", "€12.50"],
      ["1", { ...defaultFormat("currency"), symbol: "a'\"\\" }, "&quot;a&quot;#,##0.00", "a&#39;&quot;\\1.00"],
    ];
    for (const [v, f, format, shown] of cases) {
      const m = cell(v, f);
      expect(m[1]).toContain(`mso-number-format:'${format}'`);
      expect(m[2]).toBe(shown);
    }
  });
  it("a long unformatted number carries a format showing its digits", () => {
    expect(cell("123456789012")[1]).toContain("mso-number-format:'0'");
    expect(cell("1234567.89012")[1]).toContain("mso-number-format:'0.00000'");
    expect(cell("12345678901")[1]).not.toContain("mso-number-format");
  });
  it("a semicolon in a currency symbol cannot end the format", () => {
    expect(cell("1", { ...defaultFormat("currency"), symbol: "a;b" })[1]).toContain("mso-number-format:'&quot;ab&quot;#,##0.00'");
  });
  it("words under a number format get no number format", () => {
    expect(cell("n/a", defaultFormat("number"))[1]).toContain("mso-number-format:'\\@'");
  });
});
