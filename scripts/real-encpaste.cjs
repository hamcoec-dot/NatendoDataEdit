// Real-app check: cells copied from an encrypted file and pasted into plain tabs (both windows) make Save ask.
// Run: NODE_PATH=<folder with playwright> node scripts/real-encpaste.cjs <exe> <evidence folder>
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
const PORT = 9403;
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
// A made-up password for a made-up file, used only by this test.
const PASSWORD = "made-up test password 42";
const CLI = path.join(path.dirname(exe), "natendo-cli.exe");
const SECRET = path.join(OUT, "secret.csv");
fs.writeFileSync(SECRET, "name,code\r\nAnn Example,S-1001\r\nBo Sample,S-1002\r\n");
const ENC = path.join(OUT, "secret.ndenc");
const made = spawnSync(CLI, ["encrypt", SECRET, "-o", ENC, "--password-stdin"], { input: `${PASSWORD}\n`, encoding: "utf8" });
fs.rmSync(SECRET);
const plain = (n) => {
  const f = path.join(OUT, `plain${n}.csv`);
  fs.writeFileSync(f, "name,code\r\nCy Placeholder,P-1\r\nDee Mock,P-2\r\n");
  return f;
};
const FILES = [1, 2, 3, 4].map(plain);
// Wide enough for the Find all list (tab, row, column, text).
const WIDE = path.join(OUT, "plain5.csv");
fs.writeFileSync(WIDE, "a,b,c,d,e\r\n1,2,3,4,5\r\n6,7,8,9,10\r\n11,12,13,14,15\r\n");
const PICK = path.join(__dirname, "real-pickfile.ps1");

(async () => {
  backup();
  try {
    ok(made.status === 0 && fs.existsSync(ENC), `made an encrypted file (${(made.stderr || "").trim()})`);
    const p = await start([...FILES, WIDE]);
    await p.context().grantPermissions(["clipboard-read", "clipboard-write"]).catch(() => {});
    await sleep(2500);
    await dismiss(p);
    const tabOf = (page, n) => page.getByRole("tab", { name: n });
    const show = async (page, n) => {
      await tabOf(page, n).click();
      await sleep(700);
      await dismiss(page);
    };
    const cell = async (page) => {
      await page.keyboard.press("Control+Home");
      await sleep(200);
      await page.keyboard.press("ArrowDown");
      await sleep(200);
    };

    await cmd(p, "open an encrypted file");
    await sleep(1500);
    await p.screenshot({ path: path.join(OUT, "open-encrypted.png") });
    await p.locator("button", { hasText: "Choose the file" }).click();
    const picked = spawnSync("powershell", ["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File", PICK, ENC], { encoding: "utf8", timeout: 60000 });
    ok(picked.stdout.includes("picked"), `chose it in the file dialog (${(picked.stdout + picked.stderr).trim().slice(0, 200)})`);
    await sleep(800);
    await p.getByLabel("Password", { exact: true }).fill(PASSWORD);
    await p.getByRole("button", { name: "Open", exact: true }).click();
    ok(await waitFor(async () => (await tabOf(p, /secret/).count()) === 1, 30000, 300), "the encrypted file opened");
    await sleep(1000);

    const copy = async () => {
      await show(p, /secret/);
      await cell(p);
      await p.keyboard.press("Control+c");
      await sleep(1000);
    };
    const asks = async (page, what, file) => {
      const before = fs.readFileSync(file, "utf8");
      await page.keyboard.press("Control+s");
      const q = page.getByText("Keep it encrypted?");
      const asked = await waitFor(async () => (await q.count()) > 0, 8000, 200);
      ok(asked, `${what}: Save asks "Keep it encrypted?"`);
      await page.screenshot({ path: path.join(OUT, `${what.replace(/\W+/g, "-")}.png`) });
      await page.keyboard.press("Escape");
      await sleep(800);
      ok(fs.readFileSync(file, "utf8") === before, `${what}: nothing was written to the plain file`);
    };

    // A tab nothing was pasted into saves without the question.
    await show(p, /plain4/);
    await cell(p);
    await p.keyboard.type("Changed Name");
    await p.keyboard.press("Enter");
    await sleep(1000);
    await p.keyboard.press("Control+s");
    await sleep(2500);
    ok((await p.getByText("Keep it encrypted?").count()) === 0 && fs.readFileSync(FILES[3], "utf8").includes("Changed Name"), "a tab that got nothing saves as usual");

    await copy();
    await show(p, /plain1/);
    await cell(p);
    await p.keyboard.press("Control+v");
    await sleep(1500);
    await asks(p, "paste into a plain tab", FILES[0]);

    await copy();
    await show(p, /plain3/);
    await cell(p);
    await p.keyboard.press("F2");
    await sleep(500);
    await p.keyboard.press("Control+v");
    await sleep(700);
    await p.keyboard.press("Enter");
    await sleep(1000);
    await asks(p, "paste in the cell editor", FILES[2]);

    // The second window.
    await show(p, /plain2/);
    await cmd(p, "move tab to a new window");
    let two = null;
    await waitFor(async () => (two = p.context().pages().find((x) => x !== p)) && (await two.getByRole("tab", { name: /plain2/ }).count()) === 1, 20000, 300);
    ok(!!two, "plain2 moved to a second window");
    await sleep(2000);
    await dismiss(two);
    await copy();
    await two.bringToFront();
    await show(two, /plain2/);
    await cell(two);
    await two.keyboard.press("Control+v");
    await sleep(1500);
    await asks(two, "paste in the second window", FILES[1]);

    // A Copy button: the Find all list of the encrypted tab. A plain copy first, so only the button can mark.
    await p.bringToFront();
    await show(p, /plain4/);
    await cell(p);
    await p.keyboard.press("Control+c");
    await sleep(1000);
    await show(p, /secret/);
    await p.keyboard.press("Control+f");
    await sleep(500);
    await p.getByLabel("Find", { exact: true }).fill("S-1001");
    await p.getByRole("button", { name: "Find all", exact: true }).click();
    await p.getByRole("button", { name: "Copy list", exact: true }).click();
    await sleep(700);
    // The private data question, when the file raises it.
    const go = p.getByRole("button", { name: "Continue", exact: true });
    if (await go.isVisible().catch(() => false)) await go.click();
    ok(await waitFor(async () => (await p.getByText("Copied the list of").count()) > 0, 8000, 200), "copied the Find all list");
    await p.getByLabel("Find", { exact: true }).press("Escape");
    await sleep(500);
    await show(p, /plain5/);
    await cell(p);
    await p.keyboard.press("Control+v");
    await sleep(1500);
    await asks(p, "paste of a copied Find all list", WIDE);

    // Import from clipboard: the new tab asks before any file dialog.
    await copy();
    await cmd(p, "import from clipboard");
    await p.getByRole("button", { name: "Import", exact: true }).click();
    ok(await waitFor(async () => (await tabOf(p, /Clipboard/).count()) === 1, 15000, 300), "imported the clipboard into a new tab");
    await sleep(1500);
    await p.keyboard.press("Control+s");
    const q = p.getByText("Keep it encrypted?");
    ok(await waitFor(async () => (await q.count()) > 0, 8000, 200), 'Import from clipboard: Save asks "Keep it encrypted?" first');
    await p.screenshot({ path: path.join(OUT, "import-clipboard.png") });
    await p.keyboard.press("Escape");
    await sleep(800);
  } catch (e) {
    failed++;
    say(`FAIL ${e.stack || e}`);
  } finally {
    await killApp();
    restore();
    fs.rmSync(ENC, { force: true });
    info(`screenshots in ${OUT}`);
  }
  say(failed ? `${failed} FAILED` : "ALL PASS");
  process.exit(failed ? 1 : 0);
})();
