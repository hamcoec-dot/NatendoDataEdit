import { afterEach, describe, expect, it, vi } from "vitest";
import { backend } from "./backend";
import { clipPasting, copiedFrom, nativeCopy, onScreen, showing, writeClipboard } from "./clipmark";

const sources = Object.entries(import.meta.glob("../**/*.{svelte,ts}", { query: "?raw", import: "default", eager: true }) as Record<string, string>).filter(
  ([f]) => !/(\.test\.ts|\/clipmark\.ts|\/mock\.ts|^\.\/clipmark\.ts|^\.\/mock\.ts)$/.test(f),
);
const app = sources.find(([f]) => f.endsWith("/App.svelte"))?.[1] ?? "";

/** Anything that fills the clipboard (or takes hold of it to do so). */
const WRITES = /navigator\s*\??\.\s*clipboard(?!\.readText\()|execCommand|clipboardData\??\.setData|\.copyToClipboard\(|\.copyPartToClipboard\(|\.clipboardWritePrivate\(/;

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
    const CALL = /(?<![\w.]|function )(writeClipboard|writeClipboardItems|copiedFrom|engineCopy|engineCopyPart|nativeCopy)\(/;
    const calls = sources.flatMap(([f, text]) => text.split("\n").flatMap((line) => (CALL.test(line) ? [`${f.split("/").pop()}: ${line.trim()}`] : [])));
    // A new call goes in here with the sources of what it copies: every tab or file the data was read from.
    const named = calls.map((c) => /(\[[^[\]]*\]\)|, (from|setsFrom|relationsFrom|gapsFrom)\)|copiedFrom\(\)|engineCopy\(t,|engineCopyPart\(t,|onScreen\(\)\]\))/.test(c) ? "" : c);
    expect(calls.length).toBeGreaterThan(10);
    expect(named.filter(Boolean)).toEqual([]);
  });

  it("never name a file: the engine looks only at files it kept itself", () => {
    const FILE = /\{\s*file\s*[:}]|"file" in|clipCopiedFiles\([^)]*(files|string)/;
    const own = Object.values(import.meta.glob("./clipmark.ts", { query: "?raw", import: "default", eager: true }) as Record<string, string>)[0] ?? "";
    expect(own).toContain("export type Source");
    expect(own).not.toMatch(FILE);
    expect(own.split("\n").find((l) => l.startsWith("export type Source"))).not.toContain("string");
    const named = sources.flatMap(([f, text]) => text.split("\n").flatMap((line) => (/showing\(|copiedFrom\(|nativeCopy\(|writeClipboard|clipCopiedFiles/.test(line) && FILE.test(line) ? [`${f}: ${line.trim()}`] : [])));
    expect(named).toEqual([]);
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
      FolderSearchDialog: "folderSearch: true",
      PatchDialog: "patch: true",
      CombineMapper: "combine: session.token",
      SqliteDialog: "database: true",
      SetsDialog: "lists.map",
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
    const stop = showing(() => [{ folderSearch: true }, { preview: 3 }]);
    copiedFrom(...onScreen());
    stop();
    expect(files).toHaveBeenCalledWith([3], null, { folderSearch: true, patch: false, database: false });
    copiedFrom({ patch: true }, { database: true });
    expect(files).toHaveBeenLastCalledWith([], null, { folderSearch: false, patch: true, database: true });
    expect(onScreen()).toEqual([]);
  });

  it("is waited for by a paste, which asks again once it is told", async () => {
    vi.useFakeTimers({ now: 0 });
    const asked: number[] = [];
    vi.spyOn(backend(), "clipboardSeq").mockImplementation(async () => (Date.now() < 900 ? 7 : 8));
    vi.spyOn(backend(), "clipCopied").mockResolvedValue();
    vi.spyOn(backend(), "clipPasting").mockImplementation(async () => void asked.push(Date.now()));
    void nativeCopy([{ id: 1 }]);
    void clipPasting(2);
    await vi.advanceTimersByTimeAsync(5000);
    expect(asked).toEqual([0, 1000]);
    // Nothing pending: asked once, at once.
    void clipPasting(2);
    await vi.advanceTimersByTimeAsync(5000);
    expect(asked).toEqual([0, 1000, 5000]);
  });
});

describe("private clipboard writes", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  function mockNavigatorClipboard() {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(globalThis, "navigator", {
      value: { clipboard: { writeText } },
      configurable: true,
    });
    return writeText;
  }

  it("uses clipboardWritePrivate when sourcesPrivate returns true", async () => {
    const writeText = mockNavigatorClipboard();
    const priv = vi.spyOn(backend(), "sourcesPrivate").mockResolvedValue(true);
    const writePriv = vi.spyOn(backend(), "clipboardWritePrivate").mockResolvedValue(42);
    vi.spyOn(backend(), "clipCopied").mockResolvedValue();

    await writeClipboard("secret", [{ id: 1 }]);

    expect(priv).toHaveBeenCalledWith([1], [], null, { folderSearch: false, patch: false, database: false });
    expect(writePriv).toHaveBeenCalledWith("secret");
    expect(writeText).not.toHaveBeenCalled();
  });

  it("uses navigator.clipboard.writeText when sourcesPrivate returns false", async () => {
    const writeText = mockNavigatorClipboard();
    vi.spyOn(backend(), "sourcesPrivate").mockResolvedValue(false);
    const writePriv = vi.spyOn(backend(), "clipboardWritePrivate").mockResolvedValue(42);
    vi.spyOn(backend(), "clipCopied").mockResolvedValue();

    await writeClipboard("plain", [{ id: 1 }]);

    expect(writePriv).not.toHaveBeenCalled();
    expect(writeText).toHaveBeenCalledWith("plain");
  });

  it("fails closed to clipboardWritePrivate if sourcesPrivate rejects", async () => {
    const writeText = mockNavigatorClipboard();
    vi.spyOn(backend(), "sourcesPrivate").mockRejectedValue(new Error("ipc down"));
    const writePriv = vi.spyOn(backend(), "clipboardWritePrivate").mockResolvedValue(42);
    vi.spyOn(backend(), "clipCopied").mockResolvedValue();

    await writeClipboard("secret", [{ id: 1 }]);

    expect(writePriv).toHaveBeenCalledWith("secret");
    expect(writeText).not.toHaveBeenCalled();
  });

  it("never falls back to navigator.clipboard.writeText when clipboardWritePrivate rejects", async () => {
    const writeText = mockNavigatorClipboard();
    vi.spyOn(backend(), "sourcesPrivate").mockResolvedValue(true);
    vi.spyOn(backend(), "clipboardWritePrivate").mockRejectedValue(new Error("clipboard busy"));

    await expect(writeClipboard("secret", [{ id: 1 }])).rejects.toThrow("clipboard busy");
    expect(writeText).not.toHaveBeenCalled();
  });

  it("skips sourcesPrivate when clearing the clipboard with no sources", async () => {
    const writeText = mockNavigatorClipboard();
    const priv = vi.spyOn(backend(), "sourcesPrivate").mockResolvedValue(true);

    await writeClipboard("", []);

    expect(priv).not.toHaveBeenCalled();
    expect(writeText).toHaveBeenCalledWith("");
  });
});
