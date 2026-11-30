// Real-app check (Nate 2026-11-30): "Reopen ... from last time?" is asked on a plain start only. Started to open a
// file (as a double-click in File Explorer does: the path on the command line), the app opens just that file and
// asks nothing. Made-up files; the app's own session.json and recent.json are put back byte for byte.
// Run: node scripts/real-reopen-launch.cjs <exe> <evidence folder>
const { chromium } = require("playwright");
const { spawn, spawnSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");

const [exe, evidence] = process.argv.slice(2);
if (!exe || !evidence) {
  console.log(
    "usage: node scripts/real-reopen-launch.cjs <exe> <evidence folder>",
  );
  process.exit(2);
}
const WORK = path.join(evidence, "work");
fs.mkdirSync(WORK, { recursive: true });
const DATA = path.join(process.env.APPDATA, "com.natendo.dataedit");
const LOCAL = path.join(process.env.LOCALAPPDATA, "com.natendo.dataedit");
const PORT = 9389;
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
const backup = () => {
  fs.mkdirSync(BACKUP, { recursive: true });
  for (const f of ["session.json", "recent.json"])
    if (fs.existsSync(path.join(DATA, f)))
      fs.copyFileSync(path.join(DATA, f), path.join(BACKUP, f));
  fs.rmSync(path.join(BACKUP, "no-private-json"), { force: true });
  if (!fs.existsSync(path.join(DATA, "private.json")))
    fs.writeFileSync(path.join(BACKUP, "no-private-json"), "");
  else
    fs.copyFileSync(
      path.join(DATA, "private.json"),
      path.join(BACKUP, "private.json"),
    );
  const rec = path.join(LOCAL, "recovery");
  const aside = path.join(BACKUP, "recovery");
  if (fs.existsSync(rec) && !fs.existsSync(aside)) fs.renameSync(rec, aside);
};
const wipeRecovery = () => {
  const rec = path.join(LOCAL, "recovery");
  if (fs.existsSync(rec))
    fs.renameSync(rec, path.join(BACKUP, `recovery-run-${Date.now()}`));
};
const restore = () => {
  const pj = path.join(DATA, "private.json");
  if (fs.existsSync(path.join(BACKUP, "no-private-json"))) {
    if (fs.existsSync(pj))
      fs.renameSync(
        pj,
        path.join(BACKUP, `private.from-run-${Date.now()}.json`),
      );
  } else if (fs.existsSync(path.join(BACKUP, "private.json")))
    fs.copyFileSync(path.join(BACKUP, "private.json"), pj);
  wipeRecovery();
  const aside = path.join(BACKUP, "recovery");
  if (fs.existsSync(aside)) fs.renameSync(aside, path.join(LOCAL, "recovery"));
  for (const f of ["session.json", "recent.json"]) {
    const b = path.join(BACKUP, f);
    if (fs.existsSync(b)) fs.copyFileSync(b, path.join(DATA, f));
  }
  const same = ["session.json", "recent.json"].every(
    (f) => hash(path.join(BACKUP, f)) === hash(path.join(DATA, f)),
  );
  say(`the app's session.json and recent.json restored byte for byte: ${same}`);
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
      WEBVIEW2_USER_DATA_FOLDER: path.join(WORK, `wv2-${Date.now()}`),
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
      WEBVIEW2_USER_DATA_FOLDER: path.join(WORK, `wv2-${Date.now()}`),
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

(async () => {
  while (running()) {
    say("waiting for the running app to close");
    await sleep(5000);
  }
  backup();
  for (const f of ["session.json", "recent.json"])
    fs.rmSync(path.join(DATA, f), { force: true });
  try {
    const mk = (n) => {
      const f = path.join(WORK, n);
      fs.writeFileSync(f, "id,town\r\n1,Ames\r\n2,Bly\r\n");
      return f;
    };
    const a = mk("alpha.csv");
    const b = mk("beta.csv");
    const c = mk("gamma.csv");
    // Last time: alpha and beta open (the session is saved every 10 s).
    let m = await startRaw([a, b]);
    await sleep(2500);
    await m
      .locator(".dialog[role=alertdialog]")
      .getByRole("button", { name: "Not now" })
      .click({ timeout: 1000 })
      .catch(() => {});
    await sleep(12000);
    info(`run 1 tabs: ${JSON.stringify(await tabNames(m))}`);
    await killApp();
    ok(
      fs.existsSync(path.join(DATA, "session.json")),
      "last time's files were remembered",
    );

    // A plain start: the question is asked.
    m = await startRaw([]);
    const q1 = await question(m);
    ok(
      /Reopen 2 files from last time\?/.test(q1) &&
        q1.includes("alpha.csv") &&
        q1.includes("beta.csv"),
      `a plain start asks: "${q1.slice(0, 90)}"`,
    );
    await m.screenshot({ path: path.join(evidence, "plain-start-asks.png") });
    await killApp();

    // Started by opening a file (as a double-click in Explorer does): no question, just that file.
    m = await startRaw([c]);
    const q2 = await question(m);
    await sleep(1500);
    ok(q2 === "", `started with gamma.csv: no question (${q2.slice(0, 80)})`);
    const names = await tabNames(m);
    ok(
      names.length === 1 && /gamma\.csv/.test(names[0]),
      `only gamma.csv is open (${JSON.stringify(names)})`,
    );
    await m.screenshot({
      path: path.join(evidence, "file-start-no-question.png"),
    });
    await killApp();
    // ...and alpha and beta stay remembered (review F1): wait for the 10 s save there, then a plain start offers them.
    m = await startRaw([c]);
    await sleep(12500);
    await killApp();
    m = await startRaw([]);
    const q3 = await question(m);
    ok(
      /Reopen 3 files from last time\?/.test(q3) &&
        ["gamma.csv", "alpha.csv", "beta.csv"].every((n) => q3.includes(n)),
      `after a start for gamma.csv, a plain start still offers alpha and beta: "${q3.slice(0, 100)}"`,
    );
    await killApp();

    // A path that is not there (review F2): it opens nothing, so the question is still asked.
    m = await startRaw([path.join(WORK, "not-there.csv")]);
    const q4 = await question(m);
    ok(
      /from last time\?/.test(q4),
      `started with a missing file: still asked (${q4.slice(0, 60)})`,
    );
    await killApp();

    // An unreachable network path (review F3): the window must not wait for the network's time-out.
    const t0 = Date.now();
    const UNREACHABLE = String.raw`\\10.255.255.1\x\y.csv`;
    m = await startRaw([UNREACHABLE]);
    const windowMs = Date.now() - t0;
    const q5 = await m
      .locator(".dialog[role=alertdialog]")
      .waitFor({ timeout: 90000 })
      .then(
        () => Date.now() - t0,
        () => null,
      );
    info(
      `unreachable ${UNREACHABLE}: window up in ${windowMs} ms; question after ${q5 === null ? "never" : `${q5} ms`}`,
    );
    ok(
      windowMs < 8000,
      `the window comes up without waiting for the network (${windowMs} ms)`,
    );
    await killApp();
  } catch (e) {
    ok(false, String(e && e.stack ? e.stack : e));
  } finally {
    await killApp();
    restore();
    say(failed ? `${failed} FAILED` : "all passed");
    process.exit(failed ? 1 : 0);
  }
})();
