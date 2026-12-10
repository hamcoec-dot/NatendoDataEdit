// Real-app walk of the Filter columns dropdown on 1,000,000 x 40 made-up cells.
// Run: NODE_PATH=<folder with playwright> node scripts/real-colmenu.cjs <exe> <evidence folder>
const { chromium } = require("playwright");
const { spawn, spawnSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");

const [exe, evidence] = process.argv.slice(2);
if (!exe || !evidence) {
  console.log("usage: node scripts/real-shown.cjs <exe> <evidence folder>");
  process.exit(2);
}
const WORK = path.join(evidence, "work");
fs.mkdirSync(WORK, { recursive: true });
const DATA = path.join(process.env.APPDATA, "com.natendo.dataedit");
const LOCAL = path.join(process.env.LOCALAPPDATA, "com.natendo.dataedit");
const PORT = 9399;
const T0 = Date.now();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const say = (m) => console.log(`[${((Date.now() - T0) / 1000).toFixed(1)}s] ${m}`);
const ok = (cond, msg) => {
  if (!cond) failed++;
  say(`${cond ? "PASS" : "FAIL"} ${msg}`);
};
const info = (m) => say(`INFO ${m}`);
const hash = (p) => (fs.existsSync(p) ? crypto.createHash("sha256").update(fs.readFileSync(p)).digest("hex") : null);

// ---- the app's own data ----
const BACKUP = path.join(WORK, "backup");
const backup = () => {
  fs.mkdirSync(BACKUP, { recursive: true });
  for (const f of ["session.json", "recent.json"]) if (fs.existsSync(path.join(DATA, f))) fs.copyFileSync(path.join(DATA, f), path.join(BACKUP, f));
  fs.rmSync(path.join(BACKUP, "no-private-json"), { force: true });
  if (!fs.existsSync(path.join(DATA, "private.json"))) fs.writeFileSync(path.join(BACKUP, "no-private-json"), "");
  else fs.copyFileSync(path.join(DATA, "private.json"), path.join(BACKUP, "private.json"));
  // The person's recent files and session are moved aside before the app starts, so no screenshot can show a real
  // file name (they were copied above and are copied back afterwards).
  for (const f of ["session.json", "recent.json"]) if (fs.existsSync(path.join(DATA, f))) fs.renameSync(path.join(DATA, f), path.join(BACKUP, `${f}.aside-${Date.now()}`));
  const rec = path.join(LOCAL, "recovery");
  const aside = path.join(BACKUP, "recovery");
  if (fs.existsSync(rec) && !fs.existsSync(aside)) fs.renameSync(rec, aside);
};
// Nothing is deleted: copies left by the test's own stopped apps are moved into the backup folder.
const wipeRecovery = () => {
  const rec = path.join(LOCAL, "recovery");
  if (fs.existsSync(rec)) fs.renameSync(rec, path.join(BACKUP, `recovery-run-${Date.now()}`));
};
const restore = () => {
  const pj = path.join(DATA, "private.json");
  if (fs.existsSync(path.join(BACKUP, "no-private-json"))) {
    if (fs.existsSync(pj)) fs.renameSync(pj, path.join(BACKUP, `private.from-run-${Date.now()}.json`));
  } else if (fs.existsSync(path.join(BACKUP, "private.json"))) fs.copyFileSync(path.join(BACKUP, "private.json"), pj);
  wipeRecovery();
  const aside = path.join(BACKUP, "recovery");
  if (fs.existsSync(aside)) fs.renameSync(aside, path.join(LOCAL, "recovery"));
  for (const f of ["session.json", "recent.json"]) {
    const b = path.join(BACKUP, f);
    if (fs.existsSync(b)) fs.copyFileSync(b, path.join(DATA, f));
  }
  const same = ["session.json", "recent.json"].every((f) => hash(path.join(BACKUP, f)) === hash(path.join(DATA, f)));
  say(`the app's session.json and recent.json restored byte for byte: ${same}`);
};

// ---- the app ----
let browser = null;
let ctx = null;
// Only the instance this script started is ever stopped (never another one: a person's own running app is left alone).
let appPid = null;
const running = () => spawnSync("powershell", ["-NoProfile", "-Command", "(Get-Process -Name natendo-data-edit -ErrorAction SilentlyContinue | Measure-Object).Count"], { encoding: "utf8" }).stdout.trim() !== "0";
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
  browser = ctx = null;
  if (appPid !== null && alive()) spawnSync("taskkill", ["/PID", String(appPid), "/T", "/F"], { encoding: "utf8" });
  for (let i = 0; i < 20 && alive(); i++) await sleep(250);
  appPid = null;
};
const dismiss = async (p) => {
  const notNow = p.getByRole("button", { name: "Not now" });
  if (await notNow.isVisible().catch(() => false)) await notNow.click();
  await sleep(300);
  await p.locator(".header-ask button.close").click({ timeout: 800 }).catch(() => {});
};
const start = async (files) => {
  await killApp();
  wipeRecovery();
  if (running()) throw new Error("another Natendo Data Edit is running: close it first (this test never stops an app it did not start)");
  const child = spawn(exe, files, {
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
  ctx = browser.contexts()[0];
  const m = ctx.pages().find((p) => !p.url().includes("window=2"));
  await m.waitForSelector("canvas, .start, button", { timeout: 30000 });
  await sleep(1500);
  await dismiss(m);
  return m;
};
const invoke = (page, cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a).catch((e) => { throw new Error(typeof e === "string" ? e : JSON.stringify(e)); }), [cmd, args || {}]);
const cmd = async (page, q) => {
  await page.keyboard.press("Alt+q");
  await page.keyboard.type(q);
  await sleep(350);
  await page.keyboard.press("Enter");
  await sleep(600);
};
const waitFor = async (fn, ms = 15000, step = 250) => {
  const end = Date.now() + ms;
  for (;;) {
    try {
      const v = await fn();
      if (v) return v;
    } catch {}
    if (Date.now() > end) return false;
    await sleep(step);
  }
};

const OUT = path.join(WORK, `out-${Date.now()}`);
fs.mkdirSync(OUT, { recursive: true });
const N = 1000000;
const COLS = 40;
// c1 is empty, c2 holds one value, c3 is hidden by hand later; the rest differ by row.
const name = (c) => `col ${c}`;
const value = (r, c) => (c === 1 ? "" : c === 2 ? "same" : `${r}-${c}`);
const FILE = path.join(OUT, "wide.csv");
{
  const fd = fs.openSync(FILE, "w");
  let chunk = Array.from({ length: COLS }, (_, c) => name(c)).join(",") + "\r\n";
  for (let r = 1; r <= N; r++) {
    let line = "";
    for (let c = 0; c < COLS; c++) line += (c ? "," : "") + value(r, c);
    chunk += line + "\r\n";
    if (r % 20000 === 0) {
      fs.writeSync(fd, chunk);
      chunk = "";
    }
  }
  fs.writeSync(fd, chunk);
  fs.closeSync(fd);
}

(async () => {
  backup();
  try {
    const p = await start([FILE]);
    const di = () => invoke(p, "doc_info", { doc: 1 });
    await waitFor(async () => (await di()).indexed, 180000, 500);
    await dismiss(p);
    await cmd(p, "first row is header");
    ok(await waitFor(async () => (await di()).rows === N + 1, 10000, 300), "title row on");
    await sleep(1500);
    await dismiss(p);
    const shot = (n) => p.screenshot({ path: path.join(OUT, `${n}.png`) });
    const corner = p.getByRole("button", { name: "Filter columns", exact: true });
    const menu = p.getByRole("dialog", { name: "Filter columns" });
    const box = (n) => menu.locator("label.row").filter({ has: p.locator("span.v").getByText(n, { exact: true }) }).locator("input");
    const pill = p.getByTestId("column-filter-pill");
    const words = async () => (await pill.innerText().catch(() => "")).replace(/\s+/g, " ");

    // Hide "col 3" by hand.
    await p.keyboard.press("Control+Home");
    for (let i = 0; i < 3; i++) await p.keyboard.press("ArrowRight");
    await sleep(300);
    await cmd(p, "hide columns");
    await sleep(600);

    const t = await p.evaluate(async () => {
      const t0 = performance.now();
      document.querySelector('button[aria-label="Filter columns"]').click();
      const until = (f) => new Promise((r) => (function look() { const ms = performance.now() - t0; if (f() || ms > 60000) r(ms); else setTimeout(look, 2); })());
      const q = (s) => [...document.querySelectorAll(`[role="dialog"][aria-label="Filter columns"] ${s}`)];
      const counts = () => q("label.row span.n:last-child");
      const list = await until(() => q("label.row").length > 40);
      const counted = await until(() => counts().length >= 40 && counts().every((e) => /\d/.test(e.textContent)));
      return { list, counted };
    });
    ok(t.list < 200, `1,000,000 x 40: the list is up in ${t.list.toFixed(0)} ms`);
    ok(t.counted < 60000, `all counts filled after ${t.counted.toFixed(0)} ms`);
    await shot("menu");
    await menu.getByRole("button", { name: "Untick empty", exact: true }).click();
    await menu.getByRole("button", { name: "Untick one-value columns", exact: true }).click();
    ok(!(await box("col 1").isChecked()) && !(await box("col 2").isChecked()) && !(await box("col 3").isChecked()), "empty, one-value and hand-hidden columns are unticked");
    await box("col 5").click();
    await menu.getByRole("button", { name: "OK", exact: true }).click();
    await sleep(1000);
    ok(/Columns filtered: 37 of 40/.test(await words()), `the pill: ${await words()}`);
    await shot("filtered");
    ok((await di()).cols === 40, "filtering changed nothing in the file");

    await corner.click();
    await menu.waitFor();
    await sleep(800);
    ok(!(await box("col 5").isChecked()) && (await box("col 0").isChecked()), "reopened, the ticks are as left");
    await p.keyboard.press("Escape");

    await cmd(p, "delete hidden columns");
    const ask = p.getByRole("alertdialog");
    await ask.waitFor();
    const text = (await ask.innerText()).replace(/\s+/g, " ");
    ok(/4 hidden columns \(3 the column filter hides and 1 you hid\)/.test(text), `the question: ${text.slice(0, 120)}`);
    await shot("ask");
    await ask.getByRole("button", { name: "Delete them" }).click();
    ok(await waitFor(async () => (await di()).cols === 36, 180000, 500), "36 columns left");
    const at = async (row, col) => (await invoke(p, "cell_text", { doc: 1, row, col })).text;
    const kept = [0, 4, ...Array.from({ length: 34 }, (_, i) => i + 6)];
    let bad = 0;
    for (const row of [0, 1, 500000, N]) for (let i = 0; i < 36; i++) if ((await at(row, i)) !== (row ? value(row, kept[i]) : name(kept[i]))) bad++;
    ok(bad === 0, "exactly col 1, 2, 3 and 5 are gone; every checked cell is right");
    ok((await pill.count()) === 0, "the pill is gone");
    await p.keyboard.press("Control+z");
    ok(await waitFor(async () => (await di()).cols === 40, 180000, 500), "one undo brings the four columns back");
    ok((await at(N, 5)) === value(N, 5) && (await at(N, 3)) === value(N, 3), "with their values");
    await shot("undone");
  } catch (e) {
    failed++;
    say(`FAIL ${e.stack || e}`);
  } finally {
    await killApp();
    restore();
    fs.rmSync(FILE, { force: true });
    info(`screenshots in ${OUT}`);
  }
  say(failed ? `${failed} FAILED` : "ALL PASS");
  process.exit(failed ? 1 : 0);
})();
