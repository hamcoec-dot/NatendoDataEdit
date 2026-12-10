// Drives the REAL built app through the large-file work of 0.8.4: filter columns, delete the rows a filter hides,
// millions of cells to a new tab and through the clipboard, and a recovery copy. Made-up data only; the app's own
// session, recent-file and recovery data (and clipboard text) are set aside and put back.
// Usage: NODE_PATH=<playwright> node scripts/real-large.cjs <exe> <evidence folder>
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
const PORT = 9397;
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
const FILE = path.join(OUT, "large.csv");
const N = 400000;
const rows = ["id,keep,city,note,empty,same,a,b,c,d"];
for (let r = 1; r <= N; r++) rows.push(`${r},${r % 4 === 0 ? "drop" : "keep"},City ${r % 97},"say ""hi"", ${r}",,one,${r * 2},x${r},y,z${r}`);
fs.writeFileSync(FILE, rows.join("\r\n") + "\r\n");

const ps = (c, input) => spawnSync("powershell", ["-NoProfile", "-STA", "-Command", c], { encoding: "utf8", input, maxBuffer: 1 << 28 });
const CLIP = path.join(WORK, "clip-before.txt");

(async () => {
  backup();
  ps(`Get-Clipboard -Raw | Set-Content -NoNewline -Encoding utf8 '${CLIP}'`);
  try {
    const p = await start([FILE]);
    p.on("pageerror", (e) => say(`PAGEERROR ${String(e.stack || e).slice(0, 600)}`));
    p.on("console", (m) => m.type() === "error" && say(`CONSOLE ${m.text().slice(0, 600)}`));
    const di = (doc) => invoke(p, "doc_info", { doc });
    const cell = async (doc, row, col) => (await invoke(p, "cell_text", { doc, row, col })).text;
    const timed = async (label, fn) => {
      const t = Date.now();
      const v = await fn();
      info(`${label}: ${((Date.now() - t) / 1000).toFixed(1)} s`);
      return v;
    };
    const shot = (n) => p.screenshot({ path: path.join(OUT, `${n}.png`) });
    await timed("open 400,000 rows", () => waitFor(async () => (await di(1)).indexed, 60000));
    await dismiss(p);
    info(`rows ${(await di(1)).rows}, cols ${(await di(1)).cols}`);

    // ---- filter columns ----
    await cmd(p, "filter columns");
    // The button waits for the counts.
    await p.getByRole("dialog").getByRole("button", { name: "Untick empty" }).click({ timeout: 60000 });
    await shot("1-column-filter");
    await p.getByRole("dialog").getByRole("button", { name: "OK" }).click();
    await sleep(2000);
    const pill = p.getByTestId("column-filter-pill");
    await pill.waitFor({ timeout: 15000 });
    ok(/9 of 10/.test(await pill.innerText()), `column filter pill says 9 of 10 (${(await pill.innerText()).replace(/\n/g, " ")})`);
    await shot("2-pill");

    // ---- filter rows by the selected value, then delete hidden rows ----
    await p.keyboard.press("Control+Home");
    await sleep(300);
    await p.keyboard.press("ArrowDown");
    await p.keyboard.press("ArrowRight");
    await sleep(300);
    await cmd(p, "filter by selected value");
    await timed("row filter", () => waitFor(async () => (await di(1)).rows === 300001, 30000));
    ok((await di(1)).rows === 300001, `filter shows 300,000 data rows (${(await di(1)).rows})`);
    await cmd(p, "delete hidden rows");
    await sleep(800);
    await shot("3-delete-asks");
    const dlg = p.getByRole("alertdialog");
    info(`dialog: ${(await dlg.innerText()).replace(/\n/g, " ").slice(0, 300)}`);
    await dlg.getByRole("button", { name: /^Delete/ }).click();
    await timed("delete 100,000 filtered rows", () => waitFor(async () => (await di(1)).total_rows === 300001, 60000));
    let d = await di(1);
    ok(d.total_rows === 300001 && d.rows === 300001 && !d.has_filter, `100,000 filtered rows deleted, filter off (${d.total_rows})`);
    ok((await cell(1, 0, 0)) === "id" && (await cell(1, 4, 0)) === "5", "title stays; row 4 (a drop row) is gone");
    await p.keyboard.press("Control+z");
    ok(await waitFor(async () => (await di(1)).total_rows === N + 1, 30000), "one undo puts the rows back");
    await cmd(p, "clear filter");
    await sleep(800);

    // ---- everything to a new tab ----
    await p.keyboard.press("Control+Home");
    await sleep(300);
    await p.keyboard.press("Control+a");
    await sleep(500);
    // (Ctrl+A takes the block around the cell first, then everything.)
    await p.keyboard.press("Control+a");
    await sleep(500);
    await cmd(p, "selection to a new tab");
    ok(await timed("3.6 million cells to a new tab", () => waitFor(async () => (await di(2)).indexed && (await di(2)).rows >= N, 90000)), "new tab made");
    d = await di(2);
    info(`new tab rows ${d.rows} cols ${d.cols}`);
    ok(d.rows === N + 1 && d.cols === 9, "all rows, the 9 shown columns");
    ok((await cell(2, N, 3)) === `say "hi", ${N}` && (await cell(2, N, 8)) === `z${N}`, "text arrives exactly");
    await shot("4-new-tab");

    // ---- copy and paste millions of cells through the clipboard ----
    await sleep(1500);
    await p.keyboard.press("Control+Home");
    await p.keyboard.press("Control+a");
    await sleep(500);
    await p.keyboard.press("Control+c");
    // The text is on the clipboard once another program can read all of it.
    let clip = 0;
    await timed("copy 3.6 million cells (until another program can read it)", () => waitFor(async () => (clip = Number(ps("(Get-Clipboard -Raw).Length").stdout.trim())) > 20e6, 90000, 500));
    ok(clip > 20e6, `another program reads the copy: ${clip.toLocaleString()} characters`);
    await sleep(500);
    await p.keyboard.press("Control+n");
    await sleep(1500);
    await dismiss(p);
    await p.keyboard.press("Control+v");
    ok(await timed("paste 3.6 million cells", () => waitFor(async () => (await di(3)).rows >= N, 120000)), "pasted");
    // (The new file has no title row, so the copy of its data rows starts at the top.)
    ok((await cell(3, N - 1, 3)) === `say "hi", ${N}` && (await cell(3, N - 1, 8)) === `z${N}` && (await cell(3, 0, 0)) === "1", "pasted text is exact");
    await shot("5-pasted");

    // ---- a recovery copy of the big unsaved tab ----
    // (A big file's copy waits for a pause in the editing, so ask until it is taken.)
    let r = { kind: "" };
    await timed("recovery copy", () => waitFor(async () => (r = await invoke(p, "autosave", { doc: 3 })).kind !== "skipped", 150000, 5000));
    ok(r.kind === "written" || r.kind === "unchanged", `recovery copy ${JSON.stringify(r)}`);
  } catch (e) {
    failed++;
    say(`FAIL ${e.stack || e}`);
  } finally {
    await killApp();
    restore();
    ps(`$t = Get-Content -Raw -Encoding utf8 '${CLIP}'; if ($t) { Set-Clipboard -Value $t } else { Set-Clipboard -Value $null }`);
  }
  say(failed ? `${failed} FAILED` : "ALL PASS");
  process.exit(failed ? 1 : 0);
})();
