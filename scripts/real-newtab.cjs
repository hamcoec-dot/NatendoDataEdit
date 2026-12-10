// Real-app timing of results into a new tab on 1,000,000 made-up rows.
// Run: NODE_PATH=<folder with playwright> node scripts/real-newtab.cjs <exe> <evidence folder>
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
const PORT = 9401;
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
const write = (file, titles, n, row) => {
  const fd = fs.openSync(file, "w");
  let chunk = titles + "\r\n";
  for (let r = 1; r <= n; r++) {
    chunk += row(r).join(",") + "\r\n";
    if (r % 20000 === 0) {
      fs.writeSync(fd, chunk);
      chunk = "";
    }
  }
  fs.writeSync(fd, chunk);
  fs.closeSync(fd);
};
const A = path.join(OUT, "people.csv");
write(A, "id,k,city,note,e,same,a,b,c,d", N, (r) => [r, r % 500000, `City ${r % 97}`, `note ${r}`, "", "one", r * 2, `x${r}`, "y", `z${r}`]);
const B = path.join(OUT, "scores.csv");
write(B, "id,city,score,extra,more", 100000, (r) => [r * 10, `Town ${r}`, r % 1000, `e${r}`, "m"]);
const peak = () => Math.round(Number(spawnSync("powershell", ["-NoProfile", "-Command", "(Get-Process natendo-data-edit | Select-Object -First 1).PeakWorkingSet64"], { encoding: "utf8" }).stdout.trim()) / 1048576);

(async () => {
  backup();
  try {
    let p;
    const di = (doc) => invoke(p, "doc_info", { doc });
    const at = async (doc, row, col) => (await invoke(p, "cell_text", { doc, row, col })).text;
    const open = async () => {
      p = await start([A, B]);
      await waitFor(async () => (await di(1)).indexed && (await di(2)).indexed, 180000, 500);
      await dismiss(p);
      await p.getByRole("tab", { name: /people\.csv/ }).click();
      await sleep(1000);
      await dismiss(p);
    };
    const body = async () => p.locator("body").innerText();
    const until = async (re) => waitFor(async () => re.test(await body()), 300000, 100);
    const state = async (doc) => {
      const d = await di(doc);
      return JSON.stringify([d.rows, d.cols, d.modified, d.can_undo, d.revision]);
    };
    const joinDialog = async () => {
      await cmd(p, "join with another table");
      const dlg = p.getByRole("dialog", { name: /Join/ });
      await dlg.waitFor();
      await dlg.getByRole("combobox", { name: /^Other table/ }).first().selectOption("2");
      await dlg.getByRole("checkbox", { name: /This table.s first row/ }).check();
      await dlg.getByRole("checkbox", { name: /The other table.s first row/ }).check();
      return dlg;
    };

    // ---- join in place (score), for comparison ----
    await open();
    info(`open, nothing done: peak ${peak()} MB`);
    let dlg = await joinDialog();
    for (const n of ["extra", "more"]) await dlg.getByRole("checkbox", { name: n, exact: true }).uncheck();
    await sleep(2500);
    let t = Date.now();
    await dlg.getByRole("button", { name: "Join", exact: true }).click();
    ok(await waitFor(async () => (await di(1)).cols === 12, 60000, 100), `in place join: ${Date.now() - t} ms, peak ${peak()} MB`);

    // ---- duplicate alone ----
    await open();
    t = Date.now();
    await cmd(p, "make a copy of this tab");
    ok(await waitFor(async () => (await di(3)).rows === N + 1, 300000, 100), `duplicate alone: ${Date.now() - t} ms, peak ${peak()} MB`);

    // ---- join into a new tab: every column of this file, two of the other ----
    await open();
    const was = [await state(1), await state(2)];
    dlg = await joinDialog();
    await dlg.getByTestId("new-tab").check();
    await dlg.getByRole("group", { name: "From this file" }).getByRole("button", { name: "Select all", exact: true }).click();
    const theirs = dlg.getByRole("group", { name: /^From (?!this file)/ });
    await theirs.getByRole("checkbox", { name: /^city/i }).check();
    await theirs.getByRole("checkbox", { name: "score" }).check();
    await sleep(2500);
    await p.screenshot({ path: path.join(OUT, "join-dialog.png") });
    t = Date.now();
    await dlg.getByRole("button", { name: "Join", exact: true }).click();
    ok(await until(/The tab you started from is unchanged/), `join into a new tab: ${Date.now() - t} ms, peak ${peak()} MB`);
    ok((await di(3)).rows === N + 1 && (await di(3)).cols === 12 && !(await di(3)).can_undo, "1,000,000 rows x 12 columns, nothing to undo");
    ok((await at(3, 10, 10)) === "Town 1" && (await at(3, 10, 11)) === "1" && (await at(3, 11, 11)) === "" && (await at(3, N, 10)) === "Town 100000" && (await at(3, N, 9)) === `z${N}`, "matched, unmatched and last rows hold the right cells");
    ok((await state(1)) === was[0] && (await state(2)) === was[1], "both source tabs are as they were");

    // ---- remove duplicates into a new tab ----
    await open();
    let before = await state(1);
    await cmd(p, "remove duplicates");
    dlg = p.getByRole("dialog");
    await dlg.waitFor();
    await dlg.getByRole("checkbox", { name: "k", exact: true }).check();
    await dlg.getByTestId("new-tab").check();
    t = Date.now();
    await dlg.getByRole("button", { name: "OK", exact: true }).click();
    ok(await until(/The tab you started from is unchanged/), `remove duplicates into a new tab: ${Date.now() - t} ms, peak ${peak()} MB`);
    ok((await di(3)).rows === 500001 && (await state(1)) === before, "500,000 rows kept; the source is as it was");

    // ---- append into a new tab ----
    await open();
    before = await state(1);
    await cmd(p, "append another table");
    dlg = p.getByRole("dialog");
    await dlg.waitFor();
    await dlg.getByRole("combobox", { name: /^Other table/ }).first().selectOption("2").catch(() => {});
    await dlg.getByTestId("new-tab").check();
    await sleep(2000);
    t = Date.now();
    await dlg.getByRole("button", { name: "Append", exact: true }).click();
    ok(await until(/The tab you started from is unchanged/), `append into a new tab: ${Date.now() - t} ms, peak ${peak()} MB`);
    const rows = (await di(3)).rows;
    ok(rows === N + 100001 && (await state(1)) === before, `${rows} rows; the source is as it was`);
  } catch (e) {
    failed++;
    say(`FAIL ${e.stack || e}`);
  } finally {
    await killApp();
    restore();
    fs.rmSync(A, { force: true });
    fs.rmSync(B, { force: true });
    info(`screenshots in ${OUT}`);
  }
  say(failed ? `${failed} FAILED` : "ALL PASS");
  process.exit(failed ? 1 : 0);
})();
