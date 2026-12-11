// Real-app check of the long recent list: startup with 20 and with 1,000 made-up entries, search times, a missing
// file, and Clear. The person's recent.json and session.json are moved aside first and put back byte for byte.
// Run: NODE_PATH=<folder with playwright> node scripts/real-recent.cjs <exe> <evidence folder>
const { chromium } = require("playwright");
const { spawn, spawnSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");

const [exe, evidence] = process.argv.slice(2);
if (!exe || !evidence) {
  console.log("usage: node scripts/real-recent.cjs <exe> <evidence folder>");
  process.exit(2);
}
const WORK = path.join(evidence, `work-${Date.now()}`);
const BACKUP = path.join(WORK, "backup");
fs.mkdirSync(BACKUP, { recursive: true });
const DATA = path.join(process.env.APPDATA, "com.natendo.dataedit");
const FILES = ["recent.json", "session.json", "recent.json.bad"];
const PORT = 9402;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const ok = (cond, msg) => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${msg}`);
};
const hash = (p) => (fs.existsSync(p) ? crypto.createHash("sha256").update(fs.readFileSync(p)).digest("hex") : "none");
const running = () => spawnSync("powershell", ["-NoProfile", "-Command", "(Get-Process -Name natendo-data-edit -ErrorAction SilentlyContinue | Measure-Object).Count"], { encoding: "utf8" }).stdout.trim() !== "0";

let browser = null;
// Only the instance this script started is ever stopped.
let appPid = null;
const alive = () => {
  if (appPid === null) return false;
  try {
    process.kill(appPid, 0);
    return true;
  } catch {
    return false;
  }
};
const killApp = async () => {
  if (browser) await browser.close().catch(() => {});
  browser = null;
  if (alive()) spawnSync("taskkill", ["/PID", String(appPid), "/T", "/F"], { encoding: "utf8" });
  for (let i = 0; i < 40 && alive(); i++) await sleep(250);
  appPid = null;
};
// One WebView2 profile for every start, so the starts compare like with like.
const PROFILE = path.join(WORK, "wv2");
/** Start the app; `ms` is from the launch until the start page lists recent files. */
const start = async () => {
  await killApp();
  await sleep(1000);
  if (running()) throw new Error("another Natendo Data Edit is running: close it first");
  const t0 = Date.now();
  const child = spawn(exe, [], {
    env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, WEBVIEW2_USER_DATA_FOLDER: PROFILE },
    stdio: "ignore",
    detached: true,
  });
  appPid = child.pid;
  child.unref();
  for (let i = 0; i < 600; i++) {
    try {
      if ((await fetch(`http://127.0.0.1:${PORT}/json/version`)).ok) break;
    } catch {}
    await sleep(25);
  }
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`);
  const ctx = browser.contexts()[0];
  while (!ctx.pages().length) await sleep(25);
  const page = ctx.pages()[0];
  await page.waitForSelector(".empty .recent li", { timeout: 30000 });
  return { page, ms: Date.now() - t0 };
};

const made = (n) =>
  Array.from({ length: n }, (_, i) => ({ path: `\\\\?\\C:\\MadeUp\\Archivé ${i % 37}\\Sample county\\turnout ${i}.${i % 3 ? "csv" : "tsv"}`, opened: Date.now() - i * 3_600_000 }));
const seed = (n) => fs.writeFileSync(path.join(DATA, "recent.json"), JSON.stringify(made(n)));
const WORST = [
  // Worst-case wildcards: stars everywhere, 20 OR terms of 10 stars, brackets, NOT, fields, a bad query.
  ["*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*z", ""],
  [Array.from({ length: 20 }, (_, i) => `*a*e*i*o*u*t*r*n*s*${i % 2 ? "?" : ""}z`).join(" OR "), ""],
  ["?".repeat(100) + "z", ""],
  ["turnout 9?? NOT (archiv* OR sample*) ext:csv,tsv", ""],
  ["folder:*county*made* name:*turn*out* *1*2*3*4*5*6*7*8*9*0*", ""],
  ['"turnout 99', "plain"],
];
const median = (a) => [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)];

(async () => {
  if (running()) {
    console.log("STOP: Natendo Data Edit is running; nothing was touched.");
    process.exit(2);
  }
  fs.mkdirSync(DATA, { recursive: true });
  const before = Object.fromEntries(FILES.map((f) => [f, hash(path.join(DATA, f))]));
  for (const f of FILES) if (fs.existsSync(path.join(DATA, f))) fs.renameSync(path.join(DATA, f), path.join(BACKUP, f));
  try {
    // ---- startup, 20 against 1,000 (alternating, after one warm-up) ----
    seed(20);
    await start();
    const times = { 20: [], 1000: [] };
    const call = { 20: [], 1000: [] };
    for (let round = 0; round < 7; round++) {
      for (const n of round % 2 ? [1000, 20] : [20, 1000]) {
        await killApp();
        seed(n);
        const { page, ms } = await start();
        times[n].push(ms);
        call[n].push(await page.evaluate(async () => {
          const t = performance.now();
          await window.__TAURI_INTERNALS__.invoke("recent_files", { query: null });
          return performance.now() - t;
        }));
      }
    }
    for (const n of [20, 1000]) console.log(`INFO ${n} entries: startup ms ${times[n].join(", ")} (median ${median(times[n])}); recent_files median ${median(call[n]).toFixed(1)} ms`);
    ok(median(times[1000]) - median(times[20]) < 100, `startup with 1,000 is not measurably slower: ${median(times[1000])} against ${median(times[20])} ms`);

    // ---- search ----
    await killApp();
    seed(1000);
    const { page: p } = await start();
    await p.keyboard.press("Control+Shift+O");
    const box = p.locator(".recent-search");
    await box.waitFor();
    const status = p.locator("[role=dialog] .count");
    await p.waitForFunction(() => /15 of 1000/.test(document.querySelector("[role=dialog] .count")?.textContent ?? ""));
    ok(true, "newest 15 of 1000");
    // From the typed text until the answer is on screen.
    const timed = (text, expect) =>
      p.evaluate(
        ([t, e]) =>
          new Promise((resolve) => {
            const input = document.querySelector(".recent-search");
            const dlg = input.closest("[role=dialog]");
            const start = performance.now();
            const done = () => new RegExp(e).test(dlg.querySelector(".count")?.textContent.replace(/\s+/g, " ") ?? "");
            const seen = new MutationObserver(() => {
              if (!done()) return;
              seen.disconnect();
              resolve(performance.now() - start);
            });
            seen.observe(dlg, { subtree: true, childList: true, characterData: true });
            input.value = t;
            input.dispatchEvent(new Event("input", { bubbles: true }));
          }),
        [text, expect],
      );
    // Typed text to the answer on screen: the 120 ms pause before a typed search is part of it.
    for (const [text, expect] of [["turnout", "800 more"], ["999 archive", "1 file"], ["county sample 12", "file"], ["nothing here", "No recent file"], ["csv", "466 more"], ["turnout 999 OR 998", "2 files"], ["turnout NOT csv ext:tsv", "more"]]) {
      const ms = await timed(text, expect);
      ok(ms < 100 + 120 + 80, `search "${text}" typed to screen: ${ms.toFixed(1)} ms (includes the 120 ms pause)`);
    }
    // The backend call itself, 1,000 entries, worst-case wildcard queries (median of 7).
    for (const [text, kind] of [["turnout", ""], ...WORST]) {
      const ts = [];
      let last = null;
      for (let i = 0; i < 7; i++) {
        const r = await p.evaluate(async (t) => {
          const t0 = performance.now();
          const l = await window.__TAURI_INTERNALS__.invoke("recent_files", { query: { text: t, seq: 1, tz: 0, today: 0 } });
          return { ms: performance.now() - t0, matched: l.matched, hint: l.hint };
        }, text);
        ts.push(r.ms);
        last = r;
      }
      ok(median(ts) < 100, `recent_files "${text.slice(0, 40)}${text.length > 40 ? "..." : ""}": median ${median(ts).toFixed(1)} ms (max ${Math.max(...ts).toFixed(1)}), ${last.matched} matched${last.hint ? `, hint "${last.hint}"` : ""}`);
      if (kind) ok(!!last.hint, "the bad query gave a hint");
    }
    await box.fill("999 archive");
    await sleep(400);
    await p.screenshot({ path: path.join(WORK, "search.png") });
    const body = await p.locator("[role=dialog]").innerText();
    ok(!/MadeUp|C:\\/.test(body), "the page shows no full path");

    // ---- a missing file, then Clear ----
    await p.keyboard.press("Enter");
    const ask = p.locator("[role=alertdialog]");
    await ask.waitFor();
    ok(/turnout 999.tsv was not found/.test(await ask.innerText()), "a missing file says so");
    await ask.getByRole("button", { name: "Remove from list" }).click();
    await sleep(600);
    ok(JSON.parse(fs.readFileSync(path.join(DATA, "recent.json"), "utf8")).length === 999, "Remove saved 999 entries");
    ok(!fs.readdirSync(DATA).some((f) => f.endsWith(".bad")), "nothing was set aside as damaged");
    await p.keyboard.press("Control+Shift+O");
    await p.getByRole("button", { name: "Clear recent files" }).click();
    await ask.getByRole("button", { name: "Clear the list" }).click();
    await sleep(600);
    ok(fs.readFileSync(path.join(DATA, "recent.json"), "utf8") === "[]", "Clear saved an empty list");
    const logs = path.join(process.env.LOCALAPPDATA, "com.natendo.dataedit", "logs");
    const text = fs.existsSync(logs) ? fs.readdirSync(logs).map((f) => fs.readFileSync(path.join(logs, f), "utf8")).join("") : "";
    ok(!text.includes("999 archive") && !text.includes("county sample 12"), "searches are not in the app log");
  } catch (e) {
    failed++;
    console.log(`FAIL ${e.stack || e}`);
  } finally {
    await killApp();
    // The test's own files are moved into the work folder, then the person's go back.
    for (const f of FILES) {
      const live = path.join(DATA, f);
      if (fs.existsSync(live)) fs.renameSync(live, path.join(WORK, `from-test-${f}`));
      const kept = path.join(BACKUP, f);
      if (fs.existsSync(kept)) fs.copyFileSync(kept, live);
    }
    ok(FILES.every((f) => hash(path.join(DATA, f)) === before[f]), "recent.json and session.json are back byte for byte");
  }
  console.log(failed ? `${failed} FAILED` : "ALL PASS");
  process.exit(failed ? 1 : 0);
})();
