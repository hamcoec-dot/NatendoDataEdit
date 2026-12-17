// Real-app check of the quit question "Save these tabs as a session?" (4+ tabs). Made-up files only. The app's own data
// is put aside first and put back byte for byte at the end (same as real-sessions.cjs); the test session file is deleted.
// Run: NODE_PATH=<folder with playwright> node scripts/real-ask-on-quit.cjs <exe> <evidence folder>
const { chromium } = require("playwright");
const { spawn, spawnSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");

const [exe, evidence] = process.argv.slice(2);
if (!exe || !evidence) {
  console.log(
    "usage: node scripts/real-ask-on-quit.cjs <exe> <evidence folder>",
  );
  process.exit(2);
}
const WORK = path.join(evidence, "work");
fs.mkdirSync(WORK, { recursive: true });
const DATA = path.join(process.env.APPDATA, "com.natendo.dataedit");
const LOCAL = path.join(process.env.LOCALAPPDATA, "com.natendo.dataedit");
const SESS = path.join(process.env.USERPROFILE, "Documents", "Natendo Sessions");
const PORT = 9391;
const T0 = Date.now();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const say = (m) =>
  console.log(`[${((Date.now() - T0) / 1000).toFixed(1)}s] ${m}`);
const ok = (cond, msg) => {
  if (!cond) failed++;
  say(`${cond ? "PASS" : "FAIL"} ${msg}`);
};
const info = (m) => say(`INFO ${m}`);
const hash = (p) =>
  fs.existsSync(p)
    ? crypto.createHash("sha256").update(fs.readFileSync(p)).digest("hex")
    : null;

// ---- the app's own data ----
const BACKUP = path.join(WORK, "backup");
const FILES = [
  [DATA, "session.json"],
  [DATA, "recent.json"],
  [DATA, "recent_sessions.json"],
  [DATA, "private.json"],
];
const DIRS = [
  [LOCAL, "recovery"],
  [LOCAL, "journal"],
  [path.dirname(SESS), "Natendo Sessions"],
];
const backup = () => {
  fs.mkdirSync(BACKUP, { recursive: true });
  for (const [d, f] of FILES) {
    if (fs.existsSync(path.join(d, f))) fs.copyFileSync(path.join(d, f), path.join(BACKUP, f));
    else fs.writeFileSync(path.join(BACKUP, `no-${f}`), "");
  }
  for (const [d, n] of DIRS) {
    const from = path.join(d, n);
    const aside = path.join(BACKUP, `dir-${n}`);
    if (fs.existsSync(aside)) continue;
    if (fs.existsSync(from)) fs.renameSync(from, aside);
    else fs.writeFileSync(path.join(BACKUP, `no-dir-${n}`), "");
  }
};
const wipeRecovery = () => {
  const rec = path.join(LOCAL, "recovery");
  if (fs.existsSync(rec)) fs.renameSync(rec, path.join(BACKUP, `recovery-run-${Date.now()}`));
};
const restore = () => {
  for (const [d, f] of FILES) {
    const p = path.join(d, f);
    if (fs.existsSync(path.join(BACKUP, `no-${f}`))) fs.rmSync(p, { force: true });
    else if (fs.existsSync(path.join(BACKUP, f))) fs.copyFileSync(path.join(BACKUP, f), p);
  }
  for (const [d, n] of DIRS) {
    const to = path.join(d, n);
    const aside = path.join(BACKUP, `dir-${n}`);
    fs.rmSync(to, { recursive: true, force: true });
    if (fs.existsSync(aside)) fs.renameSync(aside, to);
  }
  const same = FILES.every(([d, f]) => hash(path.join(BACKUP, f)) === hash(path.join(d, f)));
  say(`the app's data files restored byte for byte: ${same}; its folders put back`);
};

// ---- the app (only the instance this script started is ever stopped) ----
let browser = null;
let ctx = null;
let appPid = null;
const running = () =>
  spawnSync(
    "powershell",
    [
      "-NoProfile",
      "-Command",
      "(Get-Process -Name natendo-data-edit -ErrorAction SilentlyContinue | Measure-Object).Count",
    ],
    { encoding: "utf8" },
  ).stdout.trim() !== "0";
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
  if (appPid !== null && alive())
    spawnSync("taskkill", ["/PID", String(appPid), "/T", "/F"], {
      encoding: "utf8",
    });
  for (let i = 0; i < 20 && alive(); i++) await sleep(250);
  appPid = null;
};
const dismiss = async (p) => {
  const notNow = p.getByRole("button", { name: "Not now" });
  if (await notNow.isVisible().catch(() => false)) await notNow.click();
  await sleep(300);
  await p
    .locator(".header-ask button.close")
    .click({ timeout: 800 })
    .catch(() => {});
};
const start = async (files) => {
  await killApp();
  wipeRecovery();
  if (running())
    throw new Error(
      "another Natendo Data Edit is running: close it first (this test never stops an app it did not start)",
    );
  const child = spawn(exe, files, {
    env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
      WEBVIEW2_USER_DATA_FOLDER: path.join(WORK, "wv2"),
    },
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
const invoke = (page, cmd, args) =>
  page.evaluate(
    ([c, a]) =>
      window.__TAURI_INTERNALS__.invoke(c, a).catch((e) => {
        throw new Error(typeof e === "string" ? e : JSON.stringify(e));
      }),
    [cmd, args || {}],
  );
const cmd = async (page, q) => {
  await page.keyboard.press("Alt+q");
  await page.keyboard.type(q);
  await sleep(350);
  await page.keyboard.press("Enter");
  await sleep(900);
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

// Started like Windows starts it, without touching the start-up question (start() above answers it).
const startRaw = async (files) => {
  await killApp();
  wipeRecovery();
  if (running())
    throw new Error("another Natendo Data Edit is running: close it first");
  const child = spawn(exe, files, {
    env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
      WEBVIEW2_USER_DATA_FOLDER: path.join(WORK, "wv2"),
    },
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
  return m;
};
const question = async (m) => {
  const box = m.locator(".dialog[role=alertdialog]");
  await box.waitFor({ timeout: 6000 }).catch(() => {});
  return (await box.isVisible().catch(() => false))
    ? ((await box.textContent()) || "").replace(/\s+/g, " ")
    : "";
};
const tabNames = (m) =>
  m.evaluate(() =>
    [...document.querySelectorAll("[data-tab-index]")].map((e) =>
      (e.textContent || "").replace(/[●×]/g, "").trim(),
    ),
  );


const dlg = (m) => m.locator(".dialog[role=alertdialog]");
const shot = (m, n) => m.screenshot({ path: path.join(evidence, `${n}.png`) }).catch(() => {});
const listDir = (d) => (fs.existsSync(d) ? fs.readdirSync(d) : []);
const ASK = ".dialog[role=alertdialog]";
const gone = async () => { for (let i = 0; i < 24 && alive(); i++) await sleep(500); return !alive(); };
const exitCmd = async (m) => { await cmd(m, "Exit"); };
const tickBox = (m) => m.locator(`${ASK} input[type=checkbox]`);

(async () => {
  while (running()) { say("waiting for the running app to close"); await sleep(5000); }
  backup();
  for (const [d, f] of FILES) fs.rmSync(path.join(d, f), { force: true });
  fs.rmSync(path.join(WORK, "wv2"), { recursive: true, force: true });
  let m;
  try {
    const mk = (n, rows) => { const f = path.join(WORK, n); fs.writeFileSync(f, "id,town\r\n" + rows.map((r, i) => `${i + 1},${r}`).join("\r\n") + "\r\n"); return f; };
    const F = ["a", "b", "c", "d"].map((x, i) => mk(`ask-${x}.csv`, [`Ames${i}`, "Bly", "Cove"]));

    // (a) 4 tabs: question, Cancel keeps the app
    m = await start(F);
    ok((await tabNames(m)).length === 4, `4 tabs open (${JSON.stringify(await tabNames(m))})`);
    await exitCmd(m);
    let q = await question(m);
    ok(/Save these tabs as a session\?/.test(q) && /You have 4 tabs open/.test(q), `quit asks: ${q.slice(0, 120)}`);
    await shot(m, "a-question");
    await m.locator(ASK).getByRole("button", { name: "Cancel" }).click();
    await sleep(800);
    ok(alive() && (await tabNames(m)).length === 4 && !(await m.locator(ASK).isVisible().catch(() => false)), "Cancel: the app stays open with 4 tabs");

    // (b) Save session -> name box -> save -> exits, file exists
    await exitCmd(m);
    await question(m);
    await m.locator(ASK).getByRole("button", { name: "Save session" }).click();
    const box = m.locator('input[aria-label="Session name"]');
    await box.waitFor({ timeout: 8000 });
    await shot(m, "b-box");
    await box.fill("AskQuitTest");
    await m.locator("[role=dialog] button.primary, [role=dialog] button:has-text('Save')").last().click();
    ok(await gone(), "after the session is saved the app exits");
    const file = path.join(SESS, "AskQuitTest.ndsession");
    ok(fs.existsSync(file), `Documents\\Natendo Sessions has AskQuitTest.ndsession (${listDir(SESS)})`);
    fs.rmSync(file, { force: true });
    ok(!fs.existsSync(file), "test session file deleted");

    // (c) Don't save + Don't ask again -> exits; next time no question; Options shows the tick off
    m = await start(F);
    await exitCmd(m);
    await question(m);
    await tickBox(m).check();
    await m.locator(ASK).getByRole("button", { name: "Don't save" }).click();
    ok(await gone(), "Don't save (with Don't ask again) exits");
    m = await start(F);
    await exitCmd(m);
    ok(!/Save these tabs/.test(await question(m)), "4 tabs again: quit shows no session question");
    ok(await gone(), "and the app exits");
    m = await start(F);
    ok((await tabNames(m)).length === 4, "4 tabs again");
    await cmd(m, "Options");
    const opt = m.locator('[data-testid=opt-ask-session]');
    await opt.waitFor({ timeout: 8000 });
    ok(!(await opt.isChecked()), "Options: the ask-to-save-a-session tick is off");
    await shot(m, "c-options");
    await opt.check();
    await sleep(500);
    ok(await opt.isChecked(), "tick turned back on");
    await m.keyboard.press("Escape");
    await sleep(500);
    await m.locator("[role=dialog] button:has-text('Close'), [role=dialog] button:has-text('Cancel'), [role=dialog] button:has-text('OK')").first().click({ timeout: 1500 }).catch(() => {});
    await sleep(500);
    await killApp();

    // (d) 3 tabs: no question
    m = await start(F.slice(0, 3));
    await exitCmd(m);
    q = await question(m);
    ok(!/Save these tabs/.test(q), "3 tabs: no session question");
    ok(await gone(), "3 tabs: the app exits");
  } catch (e) {
    ok(false, String(e && e.stack ? e.stack : e));
    if (m) await shot(m, "error");
  } finally {
    await killApp();
    restore();
    say(failed ? `${failed} FAILED` : "ALL PASS");
    process.exit(failed ? 1 : 0);
  }
})();
