// Real-app walk-through of saved sessions and kept undo history. Made-up files only. The app's own data
// (session.json, recent.json, recent_sessions.json, private.json, recovery, journal, Documents\Natendo Sessions)
// is put aside first and put back byte for byte at the end.
// Run: NODE_PATH=<folder with playwright> node scripts/real-sessions.cjs <exe> <evidence folder>
const { chromium } = require("playwright");
const { spawn, spawnSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");

const [exe, evidence] = process.argv.slice(2);
if (!exe || !evidence) {
  console.log(
    "usage: node scripts/real-sessions.cjs <exe> <evidence folder>",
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
const msg = async (m) => (((await m.locator("footer.status").textContent({ timeout: 1000 }).catch(() => "")) || "").replace(/\s+/g, " ").trim());
const cell = async (m, doc, row, col) => (await invoke(m, "cell_text", { doc, row, col: col - 1 }).catch(() => ({ text: "<none>" }))).text;
const info_ = (m, doc) => invoke(m, "doc_info", { doc });
const shot = (m, n) => m.screenshot({ path: path.join(evidence, `${n}.png`) }).catch(() => {});
const grid = (m) => m.locator("canvas:not(.ants)").first();
const clickCell = async (m, row, col) => grid(m).click({ position: { x: 60 + 100 * col, y: 40 + 24 * (row - 1) } });
const tabClick = async (m, i) => { await m.locator(`[data-tab-index="${i}"]`).first().click(); await sleep(400); };
const openSaveBox = async (m, as) => { await cmd(m, as ? "Save session as" : "Save session"); await dlg(m).getByRole("button", { name: "Save the files first" }).click({ timeout: 1500 }).then(() => sleep(2000)).catch(() => {}); await m.locator('input[aria-label="Session name"]').waitFor({ timeout: 5000 }).catch(async (e) => { info(`save box missing; status: ${await msg(m)}; dialog: ${await dlg(m).textContent({ timeout: 500 }).catch(() => "none")}`); await shot(m, "save-box-missing"); throw e; }); };
const listDir = (d) => (fs.existsSync(d) ? fs.readdirSync(d) : []);
const ndj = () => {
  const out = [];
  const walk = (d) => { for (const e of fs.existsSync(d) ? fs.readdirSync(d, { withFileTypes: true }) : []) e.isDirectory() ? walk(path.join(d, e.name)) : /\.ndj$/i.test(e.name) && out.push(e.name); };
  walk(path.join(LOCAL, "journal"));
  return out;
};
const openRecent = async (m) => { await cmd(m, "Recent sessions"); await m.locator('input[aria-label="Search recent sessions"]').waitFor({ timeout: 5000 }); await sleep(500); };
const recentRows = (m) => m.locator(".sess-list li");
const quitApp = async (m) => {
  await cmd(m, "Exit");
  for (let i = 0; i < 40 && alive(); i++) await sleep(500);
  const gone = !alive();
  if (browser) await browser.close().catch(() => {});
  browser = ctx = null;
  return gone;
};
const previewRows = (m) => m.locator('ul[aria-label="Tabs in the session"] li');

(async () => {
  while (running()) { say("waiting for the running app to close"); await sleep(5000); }
  backup();
  for (const [d, f] of FILES) fs.rmSync(path.join(d, f), { force: true });
  fs.rmSync(path.join(WORK, "wv2"), { recursive: true, force: true });
  let m;
  try {
    const mk = (n, rows) => { const f = path.join(WORK, n); fs.writeFileSync(f, "id,town\r\n" + rows.map((r, i) => `${i + 1},${r}`).join("\r\n") + "\r\n"); return f; };
    const A = mk("walk-alpha.csv", ["Ames", "Bly", "Ames", "Cove", "Dale", "Ames"]);
    const B = mk("walk-beta.csv", ["Ash", "Bay", "Cedar", "Dune", "Elm", "Fir"]);
    const C = mk("walk-gamma.csv", ["Oak", "Pine", "Rose", "Sage"]);

    // ---------- 1 ----------
    m = await start([A, B, C]);
    await sleep(1500);
    info(`tabs: ${JSON.stringify(await tabNames(m))}; doc info keys: ${Object.keys(await info_(m, 1)).join(",").slice(0, 200)}`);
    // alpha: filter on "Ames", then sort Z-A
    await tabClick(m, 0);
    await clickCell(m, 1, 2);
    await cmd(m, "Filter by selected value");
    await clickCell(m, 1, 1);
    await cmd(m, "Sort Z");
    const iA = await info_(m, 1);
    const a1 = [await cell(m, 1, 1, 1), await cell(m, 1, 2, 1), await cell(m, 1, 3, 1)];
    info(`alpha filtered=${iA.filtered} rows=${iA.rows} first ids: ${a1}; all: ${[0,1,2,3,4].map((r)=>"").length}`);
    {const d=[];for(let r=0;r<=iA.rows+1;r++)d.push(await cell(m,1,r+1,1)+"/"+await cell(m,1,r+1,2));info(`alpha dump(row0..): ${d}`);}
    await shot(m, "1-alpha");
    // beta: hide row 2
    await tabClick(m, 1);
    await clickCell(m, 2, 1);
    await cmd(m, "Hide rows");
    const b1 = [await cell(m, 2, 1, 2), await cell(m, 2, 2, 2), await cell(m, 2, 3, 2)];
    info(`beta first 3 towns after hide: ${b1}`);
    // gamma: edit cell and save
    await tabClick(m, 2);
    await clickCell(m, 1, 2);
    await m.keyboard.type("Walnut");
    await m.keyboard.press("Enter");
    await sleep(500);
    await m.keyboard.press("Control+s");
    await sleep(1500);
    const iC = await info_(m, 3);
    ok(iC.can_undo && !iC.modified && (await cell(m, 3, 1, 2)) === "Walnut", `gamma edited and saved: can_undo=${iC.can_undo} modified=${iC.modified} cell=${await cell(m, 3, 1, 2)}`);
    const setupOk = iA.filtered && b1[1] !== "Bay" ;
    ok(setupOk, `alpha filtered and beta row hidden (alpha filtered=${iA.filtered}, beta towns ${b1})`);
    await shot(m, "1-setup");
    // save session "Walk test"
    let t0 = Date.now();
    await openSaveBox(m);
    await m.locator('input[aria-label="Session name"]').fill("Walk test");
    await shot(m, "1-save-box");
    await m.locator("button.primary", { hasText: /^Save$/ }).click();
    await waitFor(() => listDir(SESS).some((f) => /Walk test/.test(f)), 15000, 100);
    const saveMs = Date.now() - t0;
    const sf = listDir(SESS);
    ok(sf.some((f) => /^Walk test/.test(f)), `session file in Documents\\Natendo Sessions: ${JSON.stringify(sf)} (${saveMs} ms to appear)`);
    await sleep(800);
    await openRecent(m);
    const txt = async () => ((await recentRows(m).allTextContents()).join(" | ")).replace(/\s+/g, " ");
    ok(/Walk test/.test(await txt()), `Recent sessions lists it: "${(await txt()).slice(0, 80)}"`);
    const search = m.locator('input[aria-label="Search recent sessions"]');
    await search.fill("Walk"); await sleep(600);
    const n1 = await recentRows(m).count();
    await search.fill("has:walk-gamma.csv"); await sleep(600);
    const n2 = await recentRows(m).count();
    await search.fill("walk-gamma"); await sleep(600);
    const n3 = await recentRows(m).count();
    await search.fill("zzzz-nothing"); await sleep(600);
    const n4 = await recentRows(m).count();
    ok(n1 === 1 && n2 === 1 && n4 === 0, `search "Walk"=${n1}, "has:walk-gamma.csv"=${n2}, "walk-gamma" (plain, info)=${n3}, nonsense=${n4}`);
    await shot(m, "1-recent");
    await m.keyboard.press("Escape"); await sleep(400);

    // ---------- 2 ----------
    // close all tabs (each closes keeping undo history), then quit
    for (let i = 0; i < 3; i++) { await m.keyboard.press("Control+w"); await sleep(700); await dlg(m).getByRole("button", { name: "Save", exact: true }).click({ timeout: 500 }).catch(() => {}); }
    info(`tabs after closing: ${JSON.stringify(await tabNames(m))}; ndj files: ${JSON.stringify(ndj())}`);
    // reopen the 3 then quit to test the quit path (files open again only to keep history at quit)
    let gone = await quitApp(m);
    ok(gone, "the app quit");
    // The undo history for gamma must have been kept (by closing); also test quit path separately below.
    m = await start([]);
    await sleep(500);
    await dlg(m).getByRole("button", { name: "Not now" }).click({ timeout: 800 }).catch(() => {});
    await sleep(500);
    await openRecent(m);
    ok(/Walk test/.test(await txt()), "Walk test is listed after the restart");
    t0 = Date.now();
    await recentRows(m).first().dblclick();
    await previewRows(m).first().waitFor({ timeout: 10000 });
    const prevMs = Date.now() - t0;
    const pr = previewRows(m);
    const prN = await pr.count();
    const ticks = await m.locator('ul[aria-label="Tabs in the session"] input[type=checkbox]:checked').count();
    ok(prN === 3 && ticks === 3, `preview lists ${prN} tabs, ${ticks} ticked (${prevMs} ms)`);
    await shot(m, "2-preview");
    await m.getByRole("button", { name: /^Open/ }).last().click();
    await waitFor(async () => (await tabNames(m)).length === 3, 20000);
    await sleep(2500);
    info(`tabs: ${JSON.stringify(await tabNames(m))}; msg: ${(await msg(m)).slice(0, 200)}`);
    // doc ids: look them up by name
    const idOf = async (name) => { for (let id = 1; id <= 8; id++) { try { const i = await info_(m, id); if ((i.name || "").includes(name) || (i.path || "").includes(name)) return id; } catch {} } return null; };
    const [ia, ib, ic] = [await idOf("walk-alpha"), await idOf("walk-beta"), await idOf("walk-gamma")];
    info(`doc ids ${ia},${ib},${ic}`);
    const iA2 = await info_(m, ia);
    const a2 = [await cell(m, ia, 1, 1), await cell(m, ia, 2, 1), await cell(m, ia, 3, 1)];
    ok(iA2.filtered && JSON.stringify(a2) === JSON.stringify(a1), `alpha filter and sort back: filtered=${iA2.filtered} ids ${a2} (was ${a1})`);
    const bNow = [await cell(m, ib, 2, 2)];
    ok(bNow[0] !== "Bay", `beta hidden row back (row 2 is now ${bNow[0]})`);
    const iC2 = await info_(m, ic);
    ok(iC2.can_undo, `gamma has undo history after restart: can_undo=${iC2.can_undo}`);
    await tabClick(m, (await tabNames(m)).findIndex((n) => /gamma/.test(n)));
    await m.keyboard.press("Control+z"); await sleep(700);
    const gUndone = await cell(m, ic, 1, 2);
    ok(gUndone === "Oak", `Undo on gamma brings back the old value: "${gUndone}"`);
    await shot(m, "2-after-open");
    await m.keyboard.press("Control+y"); await sleep(500);

    // ---------- 3 ----------
    // quit-path keeps history too: close nothing, quit with 3 tabs open (gamma has undo again after redo)
    await m.keyboard.press("Control+s"); await sleep(800);
    gone = await quitApp(m);
    ok(gone, "quit with tabs open (quit keeps undo history)");
    const keptAfterQuit = ndj();
    ok(keptAfterQuit.length >= 1, `journal has kept history after quit: ${keptAfterQuit.length} .ndj`);
    // change the GAMMA file (it has undo history): add a row on disk
    fs.appendFileSync(C, "5,Teak\r\n");
    m = await start([]);
    await sleep(500);
    await dlg(m).getByRole("button", { name: "Not now" }).click({ timeout: 800 }).catch(() => {});
    await openRecent(m);
    await recentRows(m).first().dblclick();
    await previewRows(m).first().waitFor({ timeout: 10000 });
    const ptxt = ((await previewRows(m).allTextContents()).join(" | ")).replace(/\s+/g, " ");
    ok(/walk-gamma[^|]*changed since/i.test(ptxt), `preview shows gamma as changed: "${ptxt.slice(0, 220)}"`);
    await shot(m, "3-preview-changed");
    await m.getByRole("button", { name: /^Open/ }).last().click();
    await waitFor(async () => (await tabNames(m)).length >= 3, 20000);
    await sleep(2500);
    const ms3 = await msg(m);
    const dtxt = await dlg(m).textContent({ timeout: 800 }).catch(() => "");
    const ic3 = await (async () => { for (let id = 1; id <= 8; id++) { try { const i = await info_(m, id); if ((i.path || "").includes("walk-gamma")) return i; } catch {} } return null; })();
    ok(ic3 && !ic3.can_undo, `gamma (changed on disk) has no undo history: can_undo=${ic3 && ic3.can_undo}`);
    ok(/undo/i.test(ms3 + " " + dtxt), `a plain note says so: "${(ms3 + " " + dtxt).replace(/\s+/g, " ").slice(0, 240)}"`);
    await shot(m, "3-after-open");

    // ---------- 4 ----------
    // alpha has undo history (filter/sort); clear it via right-click on its tab
    const names4 = await tabNames(m);
    const ai = names4.findIndex((n) => /alpha/.test(n));
    await tabClick(m, ai);
    const idA = await (async () => { for (let id = 1; id <= 8; id++) { try { const i = await info_(m, id); if ((i.path || "").includes("walk-alpha")) return id; } catch {} } return null; })();
    const before4 = await info_(m, idA);
    await m.locator(`[data-tab-index="${ai}"]`).first().click({ button: "right" });
    await sleep(500);
    await shot(m, "4-tab-menu");
    const item = m.getByText("Clear undo history", { exact: false }).last();
    const itemShown = await item.isVisible().catch(() => false);
    if (itemShown) await item.click(); else await cmd(m, "Clear undo history");
    await sleep(1000);
    const after4 = await info_(m, idA);
    const undoItem = m.getByRole("menuitem", { name: /^Undo/ });
    ok(itemShown, "right-click on a tab offers Clear undo history");
    ok(!after4.can_undo && !after4.can_redo, `Undo greyed after clearing: can_undo ${before4.can_undo} -> ${after4.can_undo}`);
    void undoItem;
    // tab still saved: session still lists it; save session again with replace
    ok((await tabNames(m)).some((n) => /alpha/.test(n)) && after4.modified === before4.modified, `tab still open, saved state unchanged (modified ${before4.modified} -> ${after4.modified})`);
    await shot(m, "4-cleared");

    // ---------- 6 (before 5 so history exists) ----------
    await openSaveBox(m, true);
    await m.locator('input[aria-label="Session name"]').fill("Walk test");
    await m.locator("button.primary", { hasText: /^Save$/ }).click();
    await dlg(m).waitFor({ timeout: 8000 }).catch(() => {});
    const q6 = ((await dlg(m).textContent({ timeout: 500 }).catch(() => "")) || "").replace(/\s+/g, " ");
    ok(/Replace/.test(q6), `saving the same name asks: "${q6.slice(0, 100)}"`);
    await shot(m, "6-replace");
    await dlg(m).getByRole("button", { name: "Cancel" }).click({ timeout: 800 }).catch(() => {});
    await sleep(700);
    await shot(m, "6-after-cancel");
    await m.locator('input[aria-label="Session name"]').waitFor({ timeout: 1500 }).then(() => m.getByRole("button", { name: "Cancel", exact: true }).last().click()).catch(() => {});
    await sleep(500);

    // ---------- 7 ----------
    // make sure something is kept: close gamma-less tab with history? use beta: edit+save then close
    const bi = (await tabNames(m)).findIndex((n) => /beta/.test(n));
    await tabClick(m, bi);
    await clickCell(m, 1, 2);
    await m.keyboard.type("Ashen"); await m.keyboard.press("Enter"); await sleep(400);
    await m.keyboard.press("Control+s"); await sleep(1200);
    await m.keyboard.press("Control+w"); await sleep(1500);
    info(`ndj after closing beta: ${JSON.stringify(ndj())}`);
    await cmd(m, "Recover unsaved work");
    await sleep(1500);
    await m.getByRole("button", { name: /^Manage/ }).click({ timeout: 2000 }).catch(() => {});
    await sleep(1500);
    const kept = m.locator('ul[aria-label="Kept undo history"] li');
    const keptN = await kept.count();
    const keptTxt = ((await kept.allTextContents()).join(" | ")).replace(/\s+/g, " ");
    await shot(m, "7-recovery");
    ok(keptN >= 1 && /Delete/.test(keptTxt), `Recovery lists kept undo history with Delete: ${keptN} rows "${keptTxt.slice(0, 160)}"`);
    if (keptN) {
      await kept.first().getByRole("button", { name: "Delete" }).click();
      await sleep(1200);
      await dlg(m).getByRole("button").first().click({ timeout: 600 }).catch(() => {});
      await sleep(600);
      const k2 = await m.locator('ul[aria-label="Kept undo history"] li').count();
      info(`kept rows after Delete: ${k2} (was ${keptN})`);
      ok(k2 === keptN - 1, `Delete removes the kept entry (${keptN} -> ${k2})`);
    }
    await m.getByRole("button", { name: "Close", exact: true }).last().click({ timeout: 2000 }).catch(() => {}); await sleep(500);

    // ---------- 5 ----------
    // close a saved tab with history, then turn the option off: journal has no .ndj
    const gi = (await tabNames(m)).findIndex((n) => /gamma/.test(n));
    await tabClick(m, gi);
    await clickCell(m, 1, 2); await m.keyboard.type("Elmwood"); await m.keyboard.press("Enter"); await sleep(400);
    await m.keyboard.press("Control+s"); await sleep(1200);
    await m.keyboard.press("Control+w"); await sleep(1500);
    const had = ndj().length;
    await cmd(m, "Options");
    await m.getByLabel("Keep undo history after closing").waitFor({ timeout: 5000 });
    await m.getByLabel("Keep undo history after closing").uncheck();
    await sleep(1500);
    await dlg(m).getByRole("button", { name: /^(Yes|Delete|OK)/ }).first().click({ timeout: 800 }).catch(() => {});
    await sleep(1500);
    await shot(m, "5-options-off");
    const left = ndj();
    ok(had >= 1 && left.length === 0, `Keep undo history off: .ndj files ${had} -> ${left.length} ${JSON.stringify(left)}`);
    await m.keyboard.press("Escape"); await sleep(400);
    await m.getByLabel("Keep undo history after closing").check({ timeout: 800 }).catch(() => {});
    await quitApp(m);

    // ---------- 8 ----------
    const twenty = [];
    for (let i = 1; i <= 20; i++) twenty.push(mk(`t20-${String(i).padStart(2, "0")}.csv`, ["x", "y", "z"]));
    m = await start(twenty);
    await waitFor(async () => (await tabNames(m)).length === 20, 60000);
    await sleep(2000);
    t0 = Date.now();
    await openSaveBox(m);
    await m.locator('input[aria-label="Session name"]').fill("Twenty tabs");
    await m.locator("button.primary", { hasText: /^Save$/ }).click();
    await waitFor(() => listDir(SESS).some((f) => /Twenty tabs/.test(f)), 30000, 50);
    const save20 = Date.now() - t0;
    await sleep(1000);
    for (let i = 0; i < 20; i++) { await m.keyboard.press("Control+w"); await sleep(250); }
    await sleep(1000);
    await openRecent(m);
    await m.locator('input[aria-label="Search recent sessions"]').fill("Twenty"); await sleep(600);
    t0 = Date.now();
    await recentRows(m).first().dblclick();
    await waitFor(async () => (await previewRows(m).count()) === 20, 20000, 20);
    const prev20 = Date.now() - t0;
    const n20 = await previewRows(m).count();
    await shot(m, "8-preview-20");
    t0 = Date.now();
    await m.getByRole("button", { name: /^Open/ }).last().click();
    await waitFor(async () => (await tabNames(m)).length === 20, 60000, 50);
    const open20 = Date.now() - t0;
    ok(n20 === 20 && prev20 < 1000, `20-tab session previews in ${prev20} ms (rows ${n20}); save ${save20} ms, open ${open20} ms`);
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
