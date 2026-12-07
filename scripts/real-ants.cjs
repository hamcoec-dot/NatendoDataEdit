// Drives the REAL built app on a made-up 1,000,000-row file to check the moving copy outline and its cost:
// - grid draw times while scrolling (window.__ndeDrawLog), with nothing copied and, unless --plain, with a
//   copied cell outlined (each draw also places the outline);
// - unless --plain: the outline shows after Ctrl+C, moves, Esc takes it away and nothing paints after; typing
//   ends it; a paste of the copy keeps it; Ctrl+X then Ctrl+V moves the cell and clears it; outline step cost
//   (window.__ndeAntsLog) and the app's CPU time over 30 s idle with and without the outline.
// --plain runs only the scroll timing with nothing copied (for the main build, which has no outline layer).
// The app's session, recent-file and recovery data are put back.
// Usage: NODE_PATH=<playwright> node scripts/real-ants.cjs <exe> <evidence folder> [--plain]
const { chromium } = require("playwright");
const { spawn, spawnSync } = require("child_process");
const fs = require("fs");
const path = require("path");

const [exe, evidence, flag] = process.argv.slice(2);
if (!exe || !evidence) {
  console.log("usage: node scripts/real-ants.cjs <exe> <evidence folder> [--plain]");
  process.exit(2);
}
const plain = flag === "--plain";
const WORK = path.join(evidence, "work");
fs.mkdirSync(WORK, { recursive: true });
const DATA = path.join(process.env.APPDATA, "com.natendo.dataedit");
const LOCAL = path.join(process.env.LOCALAPPDATA, "com.natendo.dataedit");
const PORT = 9433;
const T0 = Date.now();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const say = (m) => console.log(`[${((Date.now() - T0) / 1000).toFixed(1)}s] ${m}`);
const ok = (cond, msg) => {
  if (!cond) failed++;
  say(`${cond ? "PASS" : "FAIL"} ${msg}`);
};
const info = (m) => say(`INFO ${m}`);

// ---- made-up data: 1,000,000 rows ----
const FILE = path.join(evidence, "ants-1m.csv");
if (!fs.existsSync(FILE)) {
  const first = ["Ava", "Ben", "Cleo", "Dev", "Eli", "Fay", "Gus", "Hana"];
  const city = ["Northfield", "Lakeside", "Brookvale", "Hillcrest", "Riverton"];
  const fd = fs.openSync(FILE, "w");
  fs.writeSync(fd, "id,first_name,city,amount,joined\r\n");
  let buf = "";
  for (let i = 1; i <= 1000000; i++) {
    buf += `${i},${first[i % 8]},${city[i % 5]},${((i * 37) % 10000) / 100},2020-${String((i % 12) + 1).padStart(2, "0")}-${String((i % 28) + 1).padStart(2, "0")}\r\n`;
    if (buf.length > 1 << 20) {
      fs.writeSync(fd, buf);
      buf = "";
    }
  }
  fs.writeSync(fd, buf);
  fs.closeSync(fd);
}

// ---- the app's own data ----
const BACKUP = path.join(WORK, "backup");
const backup = () => {
  fs.mkdirSync(BACKUP, { recursive: true });
  for (const f of ["session.json", "recent.json"]) if (fs.existsSync(path.join(DATA, f))) fs.copyFileSync(path.join(DATA, f), path.join(BACKUP, f));
  const rec = path.join(LOCAL, "recovery");
  const aside = path.join(BACKUP, "recovery");
  if (fs.existsSync(rec) && !fs.existsSync(aside)) fs.renameSync(rec, aside);
};
const restore = () => {
  const rec = path.join(LOCAL, "recovery");
  if (fs.existsSync(rec)) fs.renameSync(rec, path.join(BACKUP, `recovery-run-${Date.now()}`));
  const aside = path.join(BACKUP, "recovery");
  if (fs.existsSync(aside)) fs.renameSync(aside, rec);
  for (const f of ["session.json", "recent.json"]) {
    const b = path.join(BACKUP, f);
    if (fs.existsSync(b)) fs.copyFileSync(b, path.join(DATA, f));
  }
  say("the app's session.json, recent.json and recovery folder put back");
};

// ---- the app (only the instance this script started is ever stopped) ----
let browser = null;
let appPid = null;
const running = () => spawnSync("powershell", ["-NoProfile", "-Command", "(Get-Process -Name natendo-data-edit -ErrorAction SilentlyContinue | Measure-Object).Count"], { encoding: "utf8" }).stdout.trim() !== "0";
const killApp = async () => {
  if (browser) await browser.close().catch(() => {});
  browser = null;
  if (appPid !== null) spawnSync("taskkill", ["/PID", String(appPid), "/T", "/F"], { encoding: "utf8" });
  appPid = null;
  await sleep(1000);
};
/** CPU seconds used so far by the app and every process under it (its WebView2). */
const cpu = () => {
  const ps = `$all = Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,UserModeTime,KernelModeTime; $ids = @(${appPid}); $more = $true; while ($more) { $more = $false; foreach ($p in $all) { if ($ids -contains $p.ParentProcessId -and -not ($ids -contains $p.ProcessId)) { $ids += $p.ProcessId; $more = $true } } }; ($all | Where-Object { $ids -contains $_.ProcessId } | Measure-Object -Property UserModeTime,KernelModeTime -Sum | Measure-Object -Property Sum -Sum).Sum / 1e7`;
  return Number(spawnSync("powershell", ["-NoProfile", "-Command", ps], { encoding: "utf8" }).stdout.trim());
};

(async () => {
  if (running()) {
    console.log("another Natendo Data Edit is running: close it first (this test never stops an app it did not start)");
    process.exit(2);
  }
  backup();
  try {
    const child = spawn(exe, [FILE], {
      env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, WEBVIEW2_USER_DATA_FOLDER: path.join(WORK, `wv2-${Date.now()}`) },
      stdio: "ignore",
      detached: true,
    });
    appPid = child.pid;
    child.unref();
    for (let i = 0; i < 60; i++) {
      try {
        if ((await fetch(`http://localhost:${PORT}/json/version`)).ok) break;
      } catch {}
      await sleep(500);
    }
    browser = await chromium.connectOverCDP(`http://localhost:${PORT}`);
    const p = browser.contexts()[0].pages()[0];
    await p.waitForSelector("canvas", { timeout: 30000 });
    const invoke = (cmd, args) => p.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args || {}]);
    // Read to the end (1M rows indexed).
    for (let i = 0; i < 240; i++) {
      const d = await invoke("doc_info", { doc: 1 }).catch(() => null);
      if (d?.indexed) break;
      await sleep(500);
    }
    await sleep(1500);
    const notNow = p.getByRole("button", { name: "Not now" });
    if (await notNow.isVisible().catch(() => false)) await notNow.click();
    await p.locator(".header-ask button.close").click({ timeout: 800 }).catch(() => {});
    await sleep(300);
    const doc = await invoke("doc_info", { doc: 1 });
    ok(doc.total_rows >= 1000000, `the 1M-row file is open (${doc.total_rows} rows)`);
    const box = await p.locator("canvas:not(.ants)").first().boundingBox();
    // Go to a cell from the top-left one, by keyboard (the real build has no test hook). Ctrl+Home lands on the
    // first data row, so grid row r is file row r + 1 (the title row is file row 0).
    const go = async (r, c) => {
      await p.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await p.keyboard.press("Control+Home");
      for (let i = 0; i < r; i++) await p.keyboard.press("ArrowDown");
      for (let i = 0; i < c; i++) await p.keyboard.press("ArrowRight");
      await sleep(250);
    };
    const snap = async () => {
      const out = [];
      for (let r = 0; r < 16; r++) for (let c = 0; c < 5; c++) out.push((await invoke("cell_text", { doc: 1, row: r, col: c })).text);
      return out;
    };
    const diff = (a, b) => a.map((v, i) => (v !== b[i] ? { i, was: v, now: b[i] } : null)).filter(Boolean);
    const overlay = () =>
      p.evaluate(() => {
        const c = [...document.querySelectorAll("canvas.ants")].filter((x) => x.offsetParent !== null)[0];
        if (!c) return { n: -1, hash: 0 };
        if (!c.width || !c.height) return { n: 0, hash: 0 };
        const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
        let n = 0;
        let hash = 0;
        for (let i = 3; i < d.length; i += 4)
          if (d[i] > 0) {
            n++;
            hash = (hash * 31 + i * 7 + d[i - 1] + d[i - 2] * 3) | 0;
          }
        return { n, hash };
      });
    const stats = (a) => {
      const s = [...a].sort((x, y) => x - y);
      const q = (f) => s[Math.min(s.length - 1, Math.floor(s.length * f))] ?? 0;
      return { n: s.length, median: q(0.5), p95: q(0.95), mean: s.reduce((x, y) => x + y, 0) / (s.length || 1) };
    };
    // 3 rounds of 150 wheel steps down then up.
    const scrollRun = async (label) => {
      await p.evaluate(() => (window.__ndeDrawLog = []));
      await p.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      for (let round = 0; round < 3; round++) {
        for (let i = 0; i < 150; i++) {
          await p.mouse.wheel(0, 120);
          await sleep(16);
        }
        for (let i = 0; i < 150; i++) {
          await p.mouse.wheel(0, -120);
          await sleep(16);
        }
      }
      await sleep(500);
      const s = stats(await p.evaluate(() => window.__ndeDrawLog));
      info(`${label}: ${s.n} draws, median ${s.median.toFixed(3)} ms, p95 ${s.p95.toFixed(3)} ms, mean ${s.mean.toFixed(3)} ms`);
      return s;
    };
    await go(3, 1);
    await scrollRun("scroll, nothing copied (warm-up)");
    await scrollRun("scroll, nothing copied");
    if (!plain) {
      await go(3, 1);
      await p.keyboard.press("Control+c");
      await sleep(500);
      const o1 = await overlay();
      ok(o1.n > 0, `Ctrl+C shows the outline in the real app (${o1.n} px)`);
      await p.screenshot({ path: path.join(evidence, "real-copy-outline.png"), clip: { x: box.x, y: box.y, width: Math.min(760, box.width), height: 260 } });
      await sleep(250);
      ok((await overlay()).hash !== o1.hash, "it moves");
      await p.evaluate(() => (window.__ndeAntsLog = []));
      await sleep(3000);
      const a = stats(await p.evaluate(() => window.__ndeAntsLog));
      info(`outline steps over 3 s: ${a.n}, median ${a.median.toFixed(3)} ms, p95 ${a.p95.toFixed(3)} ms`);
      ok(a.n >= 25 && a.p95 < 1, "about 12 steps a second, each well under 1 ms (p95)");
      await scrollRun("scroll, a copied cell outlined (each draw places the outline)");
      // App CPU over 30 s idle: outline showing vs nothing copied.
      await p.keyboard.press("Control+Home");
      await sleep(800);
      ok((await overlay()).n > 0, "the outline is back in view");
      let c0 = cpu();
      await sleep(30000);
      const withAnts = cpu() - c0;
      await p.keyboard.press("Escape");
      await sleep(300);
      ok((await overlay()).n === 0, "Esc takes it away");
      await p.evaluate(() => (window.__ndeAntsLog = []));
      c0 = cpu();
      await sleep(30000);
      const without = cpu() - c0;
      ok((await p.evaluate(() => window.__ndeAntsLog.length)) === 0, "nothing paints after Esc (30 s)");
      info(`app CPU over 30 s idle: ${withAnts.toFixed(2)} s with the outline, ${without.toFixed(2)} s with nothing copied`);
      // Typing ends copy mode.
      await go(3, 1);
      await p.keyboard.press("Control+c");
      await sleep(500);
      await go(8, 4);
      await p.keyboard.type("x");
      await sleep(300);
      ok((await overlay()).n === 0, "typing in a cell takes the outline away");
      await p.keyboard.press("Escape");
      await sleep(300);
      // A paste of the copy keeps it; Undo clears it.
      const before = await snap();
      await go(3, 1);
      await p.keyboard.press("Control+c");
      await sleep(600);
      await go(10, 2);
      await p.keyboard.press("Control+v");
      await sleep(1500);
      const d1 = diff(before, await snap());
      ok(d1.length === 1 && d1[0].now === before[4 * 5 + 1], `the paste put the copied value in one cell (${JSON.stringify(d1)})`);
      ok((await overlay()).n > 0, "and the outline stays (paste again)");
      await p.keyboard.press("Control+z");
      await sleep(1200);
      ok((await overlay()).n === 0 && diff(before, await snap()).length === 0, "Undo of the paste puts it back and takes the outline away");
      // Cut then paste: moves the cell, clears the outline.
      await go(5, 3);
      await p.keyboard.press("Control+x");
      await sleep(600);
      ok((await overlay()).n > 0, "Ctrl+X shows the outline");
      await go(5, 4);
      await p.keyboard.press("Control+v");
      await sleep(1500);
      const d2 = diff(before, await snap());
      ok((await overlay()).n === 0 && d2.length === 2 && d2.some((x) => x.now === before[6 * 5 + 3]), `the paste of the cut moves the cell and takes the outline away (${JSON.stringify(d2)})`);
      await p.keyboard.press("Control+z");
      await sleep(1200);
    }
  } catch (e) {
    failed++;
    say(`FAIL ${e.stack || e}`);
  } finally {
    await killApp();
    restore();
  }
  console.log(failed ? `${failed} FAILED` : "ALL PASSED");
  process.exit(failed ? 1 : 0);
})();
