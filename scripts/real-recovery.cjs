// Real-app check of the Recovery files window with made-up copies. The person's real recovery\ and versions\
// folders are moved aside first and put back intact (checked by a hash of every file) afterwards.
// Run: NODE_PATH=<folder with playwright> node scripts/real-recovery.cjs <exe> <evidence folder>
const { chromium } = require("playwright");
const { spawn, spawnSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const crypto = require("crypto");

const [exe, evidence] = process.argv.slice(2);
if (!exe || !evidence) {
  console.log("usage: node scripts/real-recovery.cjs <exe> <evidence folder>");
  process.exit(2);
}
const WORK = path.join(evidence, `work-${Date.now()}`);
const BACKUP = path.join(WORK, "backup");
fs.mkdirSync(BACKUP, { recursive: true });
const DATA = path.join(process.env.LOCALAPPDATA, "com.natendo.dataedit");
const REC = path.join(DATA, "recovery");
const VER = path.join(DATA, "versions");
const ORIG = path.join(WORK, "Sample county", "Made up");
fs.mkdirSync(ORIG, { recursive: true });
const PORT = 9403;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const ok = (cond, msg) => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${msg}`);
};
const sha = (p) => crypto.createHash("sha256").update(fs.readFileSync(p)).digest("hex");
/** Every file under a folder with its hash, in a stable order ("none" when there is no folder). */
const tree = (dir) => {
  if (!fs.existsSync(dir)) return "none";
  const out = [];
  const walk = (d) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else out.push(`${path.relative(dir, p)} ${sha(p)}`);
    }
  };
  walk(dir);
  return crypto.createHash("sha256").update(out.join("\n")).digest("hex") + ` (${out.length} files)`;
};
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
const PROFILE = path.join(WORK, "wv2");
const start = async () => {
  if (running()) throw new Error("another Natendo Data Edit is running: close it first");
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
  return ctx.pages()[0];
};

/** File > Recovery files (a click on the menu bar, no keys sent to the system). */
const openWindow = async (p) => {
  await p.getByText("File", { exact: true }).first().click();
  await p.getByText(/Recovery files/).first().click();
};

const DAY = 86400;
const now = Math.floor(Date.now() / 1000);
const layout = { delimiter: ",", quote: '"', escape: null, merge: false, skip_lines: 0 };
const csv = (n, tag) => "id,city,note\n" + Array.from({ length: n }, (_, i) => `${i},Testville ${tag},row ${i}`).join("\n") + "\n";
/** A made-up recovery copy of a session that is long gone. */
const plantCopy = (doc, title, original, ageDays, text) => {
  const stem = path.join(REC, `dead-${doc}-${doc}`);
  fs.writeFileSync(`${stem}.ndrec`, text);
  const meta = { version: 1, session: `dead-${doc}`, doc, title, path: original, ext: "csv", layout, saved: now - ageDays * DAY, rows: text.split("\n").length - 2, bytes: Buffer.byteLength(text) };
  fs.writeFileSync(`${stem}.json`, JSON.stringify(meta));
  return `${stem}.ndrec`;
};
/** A made-up earlier save (key = any 16 hex digits). */
const plantVersion = (key, original, ms, text) => {
  const dir = path.join(VER, key);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "info.json"), JSON.stringify({ path: original.toLowerCase() }));
  const f = path.join(dir, `${String(ms).padStart(13, "0")}.ndver`);
  fs.writeFileSync(f, text);
  return f;
};

(async () => {
  if (running()) {
    console.log("STOP: Natendo Data Edit is running; nothing was touched.");
    process.exit(2);
  }
  fs.mkdirSync(DATA, { recursive: true });
  const before = { recovery: tree(REC), versions: tree(VER) };
  console.log(`INFO real folders before: recovery ${before.recovery}; versions ${before.versions}`);
  for (const [name, dir] of [["recovery", REC], ["versions", VER]]) if (fs.existsSync(dir)) fs.renameSync(dir, path.join(BACKUP, name));
  fs.mkdirSync(REC, { recursive: true });
  fs.mkdirSync(VER, { recursive: true });
  try {
    const original = path.join(ORIG, "turnout-sample.csv");
    fs.writeFileSync(original, csv(5, "A"));
    const originalHash = sha(original);
    const files = {
      keep: plantCopy(1, "turnout-sample.csv", original, 1, csv(7, "B")),
      old: plantCopy(2, "budget-demo.csv", path.join(ORIG, "budget-demo.csv"), 40, csv(30, "C")),
      gone: plantCopy(3, "lost-original.csv", path.join(ORIG, "lost-original.csv"), 2, csv(3, "D")),
      damaged: path.join(REC, "dead-4-4.ndrec"),
    };
    fs.writeFileSync(files.damaged, csv(2, "E"));
    fs.writeFileSync(path.join(REC, "dead-4-4.json"), "{ not json");
    const version = plantVersion("00000000000000a1", original, (now - 12 * DAY) * 1000, csv(4, "F"));

    const p = await start();
    // ---- the start-up dialog: short folders only, with Manage ----
    await p.waitForSelector("[role=dialog]", { timeout: 30000 });
    let text = await p.locator("[role=dialog]").innerText();
    ok(/Recover unsaved work/.test(text) && /From …\\Sample county\\Made up/.test(text), "the start-up dialog offers the copies with a short folder");
    ok(!text.includes(WORK) && !/C:\\/.test(text), "no full path in the start-up dialog");
    await p.screenshot({ path: path.join(WORK, "startup.png") });
    await p.getByRole("button", { name: "Manage…" }).click();
    const rows = p.locator(".rec-list li");
    await rows.first().waitFor();
    const t0 = Date.now();
    ok((await rows.count()) === 5, `the window lists 4 copies and 1 earlier save (${await rows.count()})`);
    text = await p.locator("[role=dialog]").innerText();
    ok(!text.includes(WORK) && !/C:\\|Users\\/.test(text), "no full path in the Recovery files window");
    ok(/free on this drive/.test(text) && /Together/.test(text), "totals and free space shown");
    ok(/damaged/.test(await p.locator(".rec-list li", { hasText: "Damaged recovery copy" }).innerText()), "the damaged copy is marked");
    await p.screenshot({ path: path.join(WORK, "window.png") });
    console.log(`INFO rows on screen ${Date.now() - t0} ms after the first appeared`);

    // ---- Open: the copy becomes a tab and is then in use ----
    await p.locator(".rec-list li", { hasText: "turnout-sample.csv" }).first().click({ button: "right" });
    await p.getByRole("menuitem", { name: "Open", exact: true }).click();
    await sleep(1200);
    ok(/turnout-sample\.csv \(recovered\)/.test(await p.locator("body").innerText()), "Open recovered the copy as a new tab");
    ok(!fs.existsSync(files.keep), "the copy moved to a file of this run");
    await openWindow(p);
    await p.getByRole("button", { name: "Delete ticked…" }).waitFor({ timeout: 10000 });
    await sleep(800);
    const mine = p.locator(".rec-list li", { hasText: "in use" });
    ok((await mine.count()) === 1 && (await mine.locator("input").isDisabled()), "the recovered tab's copy shows as in use, not tickable");
    // A direct delete of that id is refused by the backend too.
    const inUse = await p.evaluate(async () => {
      const l = await window.__TAURI_INTERNALS__.invoke("recovery_manage_list");
      const it = l.items.find((i) => i.in_use);
      const r = await window.__TAURI_INTERNALS__.invoke("recovery_manage_delete", { ids: [it.id] });
      return { r, shown: JSON.stringify(l).includes("dead-") };
    });
    ok(inUse.r.in_use === 1 && inUse.r.removed.length === 0, "deleting a copy in use is refused by the app");
    ok(fs.readdirSync(REC).some((f) => f.includes("-r")), "its file is still on disk");
    ok(!inUse.shown, "the page got no file names");

    // The direct call above listed again, so this window's ids are out of date (the app then says "list again"):
    // close the window and open it afresh.
    await p.keyboard.press("Escape");
    await openWindow(p);
    await p.getByRole("button", { name: "Delete ticked…" }).waitFor({ timeout: 10000 });
    await sleep(800);
    // ---- Compare: the original is only read ----
    await p.locator(".rec-list li", { hasText: "turnout-sample.csv" }).last().click({ button: "right" });
    const tabsBefore = await p.locator("[role=tab]").count();
    await p.getByRole("menuitem", { name: /^Compare/ }).click();
    await sleep(1500);
    console.log(`INFO status: ${(await p.locator(".status, [role=status]").allInnerTexts()).join(" | ").replace(/\s+/g, " ").slice(0, 300)}`);
    ok((await p.locator("[role=tab]").count()) === tabsBefore + 2, "Compare opened the earlier save and the differences as two tabs");
    ok(sha(original) === originalHash, "the original file is byte for byte as it was");
    await p.screenshot({ path: path.join(WORK, "compare.png") });
    ok(!(await p.locator(".rec-list").count()), "the window closed");

    // ---- the original of a copy is gone: no Compare ----
    console.log(`INFO dialogs: ${(await p.locator("[role=dialog], [role=alertdialog]").allInnerTexts()).join(" || ").replace(/\s+/g, " ").slice(0, 300)}`);
    await p.screenshot({ path: path.join(WORK, "after-compare.png") });
    await openWindow(p);
    await p.getByRole("button", { name: "Delete ticked…" }).waitFor({ timeout: 10000 });
    await sleep(800);
    await p.locator(".rec-list li", { hasText: "lost-original.csv" }).click({ button: "right" });
    ok((await p.getByRole("menuitem", { name: /^Compare/ }).count()) === 0, "no Compare when the original is gone");
    await p.keyboard.press("Escape");

    // ---- Delete older than ----
    await p.getByLabel("Days").fill("30");
    await p.getByRole("button", { name: "Delete older…" }).click();
    const ask = p.locator("[role=alertdialog]");
    await ask.waitFor();
    const said = await ask.innerText();
    ok(/1 file/.test(said) && /for good/.test(said) && /Recycle Bin/.test(said), `older-than asks first with count and size: ${said.replace(/\s+/g, " ").slice(0, 120)}`);
    await ask.getByRole("button", { name: "Cancel" }).click();
    ok(fs.existsSync(files.old), "Cancel deleted nothing");
    await p.getByRole("button", { name: "Delete older…" }).click();
    await ask.waitFor();
    await ask.getByRole("button", { name: /^Delete 1 file for good/ }).click();
    await sleep(800);
    ok(!fs.existsSync(files.old) && !fs.existsSync(files.old.replace(".ndrec", ".json")), "the old copy and its description are gone from the disk");

    // ---- Delete ticked: damaged copy and the earlier save ----
    await p.locator(".rec-list li", { hasText: "Damaged recovery copy" }).locator("input").check();
    await p.locator(".rec-list li", { hasText: "turnout-sample.csv" }).last().locator("input").check();
    await p.getByRole("button", { name: "Delete ticked…" }).click();
    await ask.waitFor();
    ok(/2 files/.test(await ask.innerText()), "the confirm counts what is ticked");
    await ask.getByRole("button", { name: /^Delete 2 files for good/ }).click();
    await sleep(800);
    ok(!fs.existsSync(files.damaged) && !fs.existsSync(version) && !fs.existsSync(path.dirname(version)), "those files and the emptied folder are gone");
    ok(fs.existsSync(files.gone), "an unticked copy stays");

    // ---- leftover temporary files (made while the app runs) ----
    const tmp = path.join(REC, ".1-1-0.tmp");
    fs.writeFileSync(tmp, "junk");
    const old = new Date(Date.now() - 3 * DAY * 1000);
    fs.utimesSync(tmp, old, old);
    await p.getByRole("button", { name: "Close", exact: true }).click();
    await openWindow(p);
    await sleep(1000);
    await p.screenshot({ path: path.join(WORK, "tmp-step.png") });
    await p.getByRole("button", { name: /leftover temporary file/ }).click({ timeout: 10000 });
    await ask.waitFor();
    await ask.getByRole("button", { name: /Delete them for good/ }).click();
    await sleep(600);
    ok(!fs.existsSync(tmp), "the old temporary file was removed");

    // ---- speed: 10,000 made-up copies, worst-case wildcard searches ----
    await p.getByRole("button", { name: "Close", exact: true }).click();
    for (const f of fs.readdirSync(REC)) fs.rmSync(path.join(REC, f), { force: true, recursive: true });
    for (const f of fs.readdirSync(VER)) fs.rmSync(path.join(VER, f), { force: true, recursive: true });
    const text9 = csv(2, "P");
    for (let i = 0; i < 10000; i++) plantCopy(100 + i, `turnout ${i}.${i % 3 ? "csv" : "tsv"}`, path.join(ORIG, `Archive ${i % 37}`, `turnout ${i}.csv`), i % 90, text9);
    await openWindow(p);
    await p.locator(".rec-list li").first().waitFor({ timeout: 60000 });
    const WORST = [
      "turnout",
      "*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*z",
      Array.from({ length: 20 }, (_, i) => `*a*e*i*o*u*t*r*n*s*${i % 2 ? "?" : ""}z`).join(" OR "),
      "?".repeat(100) + "z",
      "turnout 9?? NOT (archiv* OR sample*) ext:csv,tsv size:>1b saved:<60d",
      "folder:*sample*made* name:*turn*out* *1*2*3*4*5*6*7*8*9*0*",
      '"turnout 99',
    ];
    const med = (a) => [...a].sort((x, y) => x - y)[Math.floor(a.length / 2)];
    for (const text of WORST) {
      const ts = [];
      let last = null;
      for (let i = 0; i < 7; i++) {
        const r = await p.evaluate(async (t) => {
          const t0 = performance.now();
          const f = await window.__TAURI_INTERNALS__.invoke("recovery_manage_search", { text: t, seq: 1, tz: 0 });
          return { ms: performance.now() - t0, n: f.ids.length, hint: f.hint, keys: Object.keys(f).join(",") };
        }, text);
        ts.push(r.ms);
        last = r;
      }
      ok(med(ts) < 100, `recovery_manage_search "${text.slice(0, 40)}${text.length > 40 ? "..." : ""}" over 10,000 rows: median ${med(ts).toFixed(1)} ms (max ${Math.max(...ts).toFixed(1)}), ${last.n} ids${last.hint ? `, hint "${last.hint}"` : ""}`);
      ok(last.keys === "seq,ids,hint", "the answer holds only the number, ids and a hint");
    }
    // Typed text to the matching rows on screen (includes the 120 ms pause).
    const typed = await p.evaluate(
      () =>
        new Promise((resolve) => {
          const input = document.querySelector(".rec-search");
          const start = performance.now();
          const seen = new MutationObserver(() => {
            if (!/\b2 match/.test(document.body.innerText)) return;
            seen.disconnect();
            resolve(performance.now() - start);
          });
          seen.observe(document.body, { subtree: true, childList: true, characterData: true });
          input.value = '"turnout 999." OR "turnout 998."';
          input.dispatchEvent(new Event("input", { bubbles: true }));
        }),
    );
    ok(typed < 100 + 120 + 80, `typed search on screen with 10,000 rows: ${typed.toFixed(1)} ms (includes the 120 ms pause)`);
    ok((await p.locator("body").innerText()).includes("2 match"), "an OR search of 10,000 rows lists the 2 files");
    await p.screenshot({ path: path.join(WORK, "search-10000.png") });
    await p.getByRole("button", { name: "Close", exact: true }).click();
    await openWindow(p);
    await p.getByRole("button", { name: "Show folder…" }).waitFor({ timeout: 60000 });

    // ---- Show folder warns first ----
    await p.getByRole("button", { name: "Show folder…" }).click();
    await ask.waitFor();
    ok(/not encrypted/.test(await ask.innerText()), "Show folder warns the copies are not encrypted");
    await ask.getByRole("button", { name: "Cancel" }).click();
    await sleep(300);
    ok(true, "(the folder is not opened by this test)");
  } catch (e) {
    failed++;
    console.log(`FAIL ${e.stack || e}`);
  } finally {
    await killApp();
    // The test's folders are moved into the work folder, then the person's go back.
    for (const [name, dir] of [["recovery", REC], ["versions", VER]]) {
      if (fs.existsSync(dir)) fs.renameSync(dir, path.join(WORK, `from-test-${name}`));
      const kept = path.join(BACKUP, name);
      if (fs.existsSync(kept)) fs.renameSync(kept, dir);
    }
    ok(tree(REC) === before.recovery && tree(VER) === before.versions, "the real recovery and versions folders are back, every file unchanged");
  }
  console.log(failed ? `${failed} FAILED` : "ALL PASS");
  process.exit(failed ? 1 : 0);
})();
