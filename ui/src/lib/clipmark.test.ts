import { describe, expect, it } from "vitest";

const sources = Object.entries(import.meta.glob("../**/*.{svelte,ts}", { query: "?raw", import: "default", eager: true }) as Record<string, string>).filter(
  ([f]) => !/(\.test\.ts|\/clipmark\.ts|\/mock\.ts|^\.\/clipmark\.ts|^\.\/mock\.ts)$/.test(f),
);
const app = sources.find(([f]) => f.endsWith("/App.svelte"))?.[1] ?? "";

/** Anything that fills the clipboard (or takes hold of it to do so). */
const WRITES = /navigator\s*\??\.\s*clipboard(?!\.readText\()|execCommand|clipboardData\??\.setData|\.copyToClipboard\(/;

describe("clipboard writes", () => {
  it("all go through clipmark, which records the tab they came from", () => {
    expect(app).not.toBe("");
    const bypass = sources.flatMap(([f, text]) => text.split("\n").flatMap((line, i) => (WRITES.test(line) ? [`${f}:${i + 1}: ${line.trim()}`] : [])));
    expect(bypass).toEqual([]);
  });

  it("include the browser's own copy and cut", () => {
    expect(app).toContain("oncopycapture={onCopyCut}");
    expect(app).toContain("oncutcapture={onCopyCut}");
  });
});
