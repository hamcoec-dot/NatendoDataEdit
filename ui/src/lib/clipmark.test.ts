import { afterEach, describe, expect, it, vi } from "vitest";
import { backend } from "./backend";
import { copiedFrom, nativeCopy, onScreen, showing } from "./clipmark";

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

  it("each name what they copy from", () => {
    const CALL = /(?<![\w.]|function )(writeClipboard|writeClipboardItems|copiedFrom|engineCopy|nativeCopy)\(/;
    const calls = sources.flatMap(([f, text]) => text.split("\n").flatMap((line) => (CALL.test(line) ? [`${f.split("/").pop()}: ${line.trim()}`] : [])));
    // A new call goes in here with the sources of what it copies: every tab or file the data was read from.
    const named = calls.map((c) => /(\[[^[\]]*\]\)|, (from|setsFrom|relationsFrom|gapsFrom)\)|copiedFrom\(\)|engineCopy\(t,|onScreen\(\)\]\))/.test(c) ? "" : c);
    expect(calls.length).toBeGreaterThan(10);
    expect(named.filter(Boolean)).toEqual([]);
  });

  it("include what dialogs and lists show of other tabs and files", () => {
    const shows: Record<string, string> = {
      FindPanel: "results",
      JoinDialog: "other",
      MatchDialog: "other",
      StreetDialog: "other",
      UpdatesDialog: "other",
      ToolsDialog: "other",
      ValueEditor: "other",
      ChecksDialog: "others",
      ImportDialog: "preview: start.id",
      FolderSearchDialog: "report?.hits",
      PatchDialog: "file: path",
      CombineMapper: "combine: session.token",
      SqliteDialog: "file: path",
    };
    for (const [name, what] of Object.entries(shows)) {
      const text = sources.find(([f]) => f.endsWith(`/${name}.svelte`))?.[1] ?? "";
      expect(text.split("\n").find((l) => l.includes("showing(() =>")) ?? name, name).toContain(what);
    }
    // A dialog that offers other open tabs says which one it shows.
    for (const [f, text] of sources) if (f.endsWith(".svelte") && !f.endsWith("/App.svelte") && /\bothers\??: (OtherTable|\{ id)/.test(text)) expect(text, f).toContain("showing(() =>");
    expect(app).toContain("...onScreen()]");
  });
});

describe("a copy by the browser itself", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  async function told(counts: (at: number) => number): Promise<number[]> {
    vi.useFakeTimers({ now: 0 });
    const at: number[] = [];
    vi.spyOn(backend(), "clipboardSeq").mockImplementation(async () => counts(Date.now()));
    vi.spyOn(backend(), "clipCopied").mockImplementation(async () => void at.push(Date.now()));
    void nativeCopy([{ id: 1 }]);
    await vi.advanceTimersByTimeAsync(5000);
    return at;
  }

  it("is told again until a late write moves the count", async () => {
    const at = await told((now) => (now < 900 ? 7 : 8));
    expect(at.at(-1)).toBe(1000);
  });

  it("gives up after 2 seconds", async () => {
    expect((await told(() => 7)).at(-1)).toBe(2000);
  });

  it("tells of files that are not open", () => {
    const files = vi.spyOn(backend(), "clipCopiedFiles").mockResolvedValue();
    const stop = showing(() => [{ file: "C:/made-up/a.csv" }, { preview: 3 }]);
    copiedFrom(...onScreen());
    stop();
    expect(files).toHaveBeenCalledWith(["C:/made-up/a.csv"], [3], null);
    expect(onScreen()).toEqual([]);
  });
});
