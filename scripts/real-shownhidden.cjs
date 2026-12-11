// Real-app walk of "shown cells only" and "hidden cells only" on 1,000,000 x 10 made-up cells: copies of the tab
// (counts, time, peak memory against a plain copy) and Export "Which cells" to CSV. No key presses to the desktop.
// Run: NODE_PATH=<folder with playwright> node scripts/real-shownhidden.cjs <exe> <evidence folder>
const { chromium } = require("playwright");
const { spawn, spawnSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");

const [exe, evidence] = process.argv.slice(2);
if (!exe || !evidence) {
  console.log("usage: node scripts/real-shownhidden.cjs <exe> <evidence folder>");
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
const N = 1000000;
const TITLES = ["id", "group", "city", "note", "e", "same", "a", "b", "c", "d"];
const row = (r) => [String(r), `g${r % 10}`, `City ${r % 97}`, `note ${r}`, "", "one", String(r * 2), `x${r}`, "y", `z${r}`];
const FILE = path.join(OUT, "people.csv");
{
  const fd = fs.openSync(FILE, "w");
  let chunk = TITLES.join(",") + "\r\n";
  for (let r = 1; r <= N; r++) {
    chunk += row(r).join(",") + "\r\n";
    if (r % 20000 === 0) {
      fs.writeSync(fd, chunk);
      chunk = "";
    }
  }
  fs.writeSync(fd, chunk);
  fs.closeSync(fd);
}
// Data row 1 is hidden by hand; the row filter hides group g3.
const gone = [];
const stays = [];
for (let r = 1; r <= N; r++) (r === 1 || r % 10 === 3 ? gone : stays).push(r);
const HIDDEN = [3, 4, 5]; // "note" by hand; "e" and "same" by Filter columns
const SHOWN = TITLES.map((_, c) => c).filter((c) => !HIDDEN.includes(c));
const ALL = TITLES.map((_, c) => c);
const num = (n) => n.toLocaleString("en-US");
const peak = () => Math.round(Number(spawnSync("powershell", ["-NoProfile", "-Command", `(Get-Process -Id ${appPid}).PeakWorkingSet64`], { encoding: "utf8" }).stdout.trim()) / 1048576);

(async () => {
  backup();
  try {
    let p;
    const di = (doc) => invoke(p, "doc_info", { doc });
    const at = async (doc, r, c) => (await invoke(p, "cell_text", { doc, row: r, col: c })).text;
    const body = async () => p.locator("body").innerText();
    const shot = (n) => p.screenshot({ path: path.join(OUT, `${n}.png`) });
    const state = async () => {
      const d = await di(1);
      return JSON.stringify([d.rows, d.cols, d.modified, d.can_undo, d.revision, d.hidden_rows, await at(1, 0, 3), await at(1, 1, 3)]);
    };
    const goto = async (col) => {
      await p.keyboard.press("Control+Home");
      for (let i = 0; i < col; i++) await p.keyboard.press("ArrowRight");
      await sleep(300);
    };
    // A fresh app, then: a hand-hidden column, the column filter, the row filter and a hand-hidden row.
    const open = async () => {
      await killApp();
      const s = path.join(DATA, "session.json");
      if (fs.existsSync(s)) fs.renameSync(s, path.join(BACKUP, `session.from-run-${Date.now()}.json`));
      p = await start([FILE]);
      await waitFor(async () => (await di(1)).indexed, 180000, 500);
      await dismiss(p);
      if ((await di(1)).rows !== N + 1) throw new Error("the file did not open as made");
      // The made-up file's title row is recognised on opening (no command needed).
      await goto(3);
      await cmd(p, "hide columns");
      await p.getByRole("button", { name: "Filter columns", exact: true }).click();
      const menu = p.getByRole("dialog", { name: "Filter columns" });
      await menu.waitFor();
      for (const n of ["e", "same"]) await menu.locator("label.row").filter({ has: p.locator("span.v").getByText(n, { exact: true }) }).locator("input").click();
      await menu.getByRole("button", { name: "OK", exact: true }).click();
      await sleep(800);
      await goto(1);
      await cmd(p, "filter menu for this column");
      const rows = p.getByRole("dialog", { name: "Filter group" });
      await rows.waitFor();
      const g3 = rows.locator("label", { hasText: "g3" }).locator("input");
      await g3.waitFor({ timeout: 60000 });
      await g3.click();
      await shot("row-filter-menu");
      await rows.getByRole("button", { name: "OK", exact: true }).click();
      if (!(await waitFor(async () => (await di(1)).rows === N + 1 - 100000, 60000, 200))) throw new Error(`row filter: ${(await di(1)).rows} rows`);
      await goto(0);
      await cmd(p, "hide rows");
      if (!(await waitFor(async () => (await di(1)).rows === stays.length + 1, 60000, 200))) throw new Error(`hand-hidden row: ${(await di(1)).rows} rows`);
      await sleep(1500);
      await dismiss(p);
    };
    /** Run a command that makes tab 2; the time from Enter until the tab is there (and its status line, if given). */
    const make = async (label, query, rows, said) => {
      const base = peak();
      await p.keyboard.press("Alt+q");
      await p.keyboard.type(query);
      await sleep(350);
      const t = Date.now();
      await p.keyboard.press("Enter");
      const done = await waitFor(async () => (!said || said.test(await body())) && (await di(2)).indexed && [rows].flat().includes((await di(2)).rows), 300000, 50);
      const ms = Date.now() - t;
      await sleep(500);
      ok(done, `${label}: ${ms} ms, peak ${peak()} MB (before it: ${base} MB)`);
      return ms;
    };
    const check = async (label, rowIds, cols) => {
      const d = await di(2);
      ok(d.rows === rowIds.length + 1 && d.cols === cols.length, `${label}: ${num(d.rows - 1)} rows x ${d.cols} columns (want ${num(rowIds.length)} x ${cols.length}), tab "${d.name}"`);
      let bad = 0;
      for (const i of [0, 1, 2, Math.floor(rowIds.length / 2), rowIds.length - 1]) for (let c = 0; c < cols.length; c++) if ((await at(2, i + 1, c)) !== row(rowIds[i])[cols[c]]) bad++;
      for (let c = 0; c < cols.length; c++) if ((await at(2, 0, c)) !== TITLES[cols[c]]) bad++;
      ok(bad === 0, `${label}: titles and sampled rows hold the right cells (${bad} wrong)`);
    };
    const copyCase = async (label, query, rowIds, cols, said, prepare) => {
      await open();
      if (prepare) await prepare();
      const was = await state();
      await make(label, query, rowIds.length + 1, said && new RegExp(`${said}: ${num(rowIds.length)} rows × ${cols.length} columns`));
      await shot(label.replace(/\W+/g, "-"));
      await check(label, rowIds, cols);
      ok((await state()) === was && !(await di(1)).modified, `${label}: the source tab is unchanged and not modified`);
    };

    // ---- plain copy, for comparison ----
    await open();
    let was = await state();
    await make("plain copy", "make a copy of this tab", [N + 1, stays.length + 1], null);
    info(`plain copy gave ${num((await di(2)).rows)} rows x ${(await di(2)).cols} columns, tab "${(await di(2)).name}"`);
    ok((await state()) === was, "plain copy: the source is unchanged");

    await copyCase("shown cells only", "make a copy of this tab: shown cells only", stays, SHOWN, "Shown cells only");
    await copyCase("hidden cells only", "make a copy of this tab: hidden cells only", gone, HIDDEN, "The hidden columns of the hidden rows");
    await copyCase("rows only hidden", "make a copy of this tab: hidden cells only", gone, ALL, "The hidden rows", async () => {
      await cmd(p, "unhide all columns");
      await sleep(800);
    });

    // ---- "Which cells: Hidden cells only" to files. Export offers no CSV, so: Export to JSON Lines (rows as lists),
    // and Split into files (which writes CSV) with one part big enough for every row. ----
    const toFile = async (label, title, editId, target, file, press, done) => {
      const stamp = path.join(OUT, `${label.replace(/\W+/g, "-")}.stamp`);
      const base = peak();
      const w = spawn("pwsh", ["-NoProfile", "-File", path.join(__dirname, "uia-save-dialog.ps1"), target, stamp, "90", title, editId], { stdio: ["ignore", "pipe", "pipe"] });
      let wout = "";
      w.stdout.on("data", (d) => (wout += d));
      await press();
      const said = await waitFor(async () => done.test(await body()), 180000, 50);
      const end = Date.now();
      ok(said && fs.existsSync(file), `${label}: ${end - Number(fs.existsSync(stamp) ? fs.readFileSync(stamp, "utf8").trim() : 0)} ms, peak ${peak()} MB (before it: ${base} MB) ${said ? "" : wout}`);
      const lines = fs.readFileSync(file, "utf8").replace(/^\uFEFF/, "").split(/\r?\n/);
      if (lines[lines.length - 1] === "") lines.pop();
      return lines;
    };
    const choose = async () => {
      const which = p.getByTestId("which-cells");
      await which.waitFor();
      await which.selectOption("hidden");
      ok(await waitFor(async () => /The hidden columns of the hidden rows\./.test(await body()), 30000, 100), "the dialog says what Hidden takes");
    };
    const verify = (label, lines, fields, want) => {
      const widths = [...new Set(lines.map((l) => fields(l).length))];
      ok(lines.length === want.length && widths.length === 1 && widths[0] === HIDDEN.length, `${label}: ${num(lines.length)} lines of ${widths} columns (want ${num(want.length)} of ${HIDDEN.length})`);
      let bad = 0;
      for (let i = 0; i < want.length; i++) if (!lines[i] || JSON.stringify(fields(lines[i])) !== JSON.stringify(want[i])) bad++;
      ok(bad === 0, `${label}: every line is the right one (${bad} wrong)`);
    };
    const values = gone.map((r) => HIDDEN.map((c) => row(r)[c]));

    await open();
    was = await state();
    await cmd(p, "export…");
    await p.getByTestId("which-cells").waitFor();
    await p.locator("select", { has: p.locator('option[value="json_lines"]') }).selectOption("json_lines");
    await p.getByLabel(/Rows as lists/).check();
    await choose();
    await shot("export-dialog");
    const jl = path.join(OUT, "hidden.jsonl");
    const exported = await toFile("export of the hidden cells (JSON Lines)", "Export", "1001", jl, jl, () => p.getByRole("button", { name: "Export to file…", exact: true }).click(), /Exported [\d,]+ rows/);
    // Rows as lists: the names may or may not lead as a line of their own.
    const named = exported.length === values.length + 1;
    verify("export file", exported, (l) => JSON.parse(l), named ? [HIDDEN.map((c) => TITLES[c]), ...values] : values);
    ok((await state()) === was && !(await di(1)).modified, "export: the source tab is unchanged and not modified");

    await cmd(p, "split into files");
    await p.getByRole("radio", { name: "Every" }).check();
    await p.locator('input[type="number"]').fill("200000");
    await choose();
    await shot("split-dialog");
    const dir = path.join(OUT, "split");
    fs.mkdirSync(dir);
    const first = path.join(dir, "part.csv");
    const press = async () => {
      await p.getByRole("button", { name: "Choose…", exact: true }).click();
      await waitFor(() => fs.readdirSync(dir).length > 0, 120000, 50);
    };
    const stamp = path.join(OUT, "split.stamp");
    const base = peak();
    const w = spawn("pwsh", ["-NoProfile", "-File", path.join(__dirname, "uia-save-dialog.ps1"), dir, stamp, "90", "Choose the folder for the new files", "1152"], { stdio: ["ignore", "pipe", "pipe"] });
    let wout = "";
    w.stdout.on("data", (d) => (wout += d));
    await press();
    await sleep(3000);
    const made = fs.readdirSync(dir);
    ok(made.length === 1 && made[0].endsWith(".csv"), `split of the hidden cells: files ${made}, peak ${peak()} MB (before it: ${base} MB) ${made.length ? "" : wout}`);
    const csv = fs.readFileSync(path.join(dir, made[0] || path.basename(first)), "utf8").replace(/^\uFEFF/, "").split(/\r?\n/);
    if (csv[csv.length - 1] === "") csv.pop();
    verify("CSV file", csv, (l) => l.split(","), [HIDDEN.map((c) => TITLES[c]), ...values]);
    ok((await state()) === was && !(await di(1)).modified, "split: the source tab is unchanged and not modified");
    await shot("split-done");
  } catch (e) {
    failed++;
    say(`FAIL ${e.stack || e}`);
    await ctx?.pages()[0]?.screenshot({ path: path.join(OUT, "failed.png") }).catch(() => {});
  } finally {
    await killApp();
    restore();
    fs.rmSync(FILE, { force: true });
    info(`screenshots in ${OUT}`);
  }
  say(failed ? `${failed} FAILED` : "ALL PASS");
  process.exit(failed ? 1 : 0);
})();
