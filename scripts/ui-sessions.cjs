// UI test of saved sessions (.ndsession) against the vite dev server (browser stub):
// open 3 files, set freeze/width/hidden column/filter/sort/selection, Save session,
// close everything, Open session (the list first, nothing opens until Open),
// check each tab came back; Replace/Add, a changed file, a missing file (Find it),
// a network file, Cancel, a session handed in by Windows, and Recent sessions.
// Run: (cd ui && node ../node_modules/vite/bin/vite.js --port 5391 --strictPort) then
// NODE_PATH=<folder with playwright> node scripts/ui-sessions.cjs <screenshot dir> [url]
const { chromium } = require("playwright");
const path = require("path");
const out = process.argv[2] || ".";
const url = process.argv[3] || "http://localhost:5391";
(async () => {
  const b = await chromium.launch({ channel: "msedge" });
  const p = await (await b.newContext({ viewport: { width: 1360, height: 860 } })).newPage();
  const errors = [];
  p.on("pageerror", (e) => { errors.push(String(e)); console.log("PAGEERR", String(e).slice(0, 300)); });
  await p.goto(url);
  await p.waitForTimeout(1200);
  let failed = 0;
  const ok = (cond, msg) => {
    if (!cond) failed++;
    console.log(`${cond ? "PASS" : "FAIL"} ${msg}`);
  };
  const wait = (ms = 400) => p.waitForTimeout(ms);
  const tabs = () => p.evaluate(() => window.__nde.tabs.length);
  const status = async () => ((await p.textContent("footer.status")) ?? "").replace(/\s+/g, " ").trim();
  const run = (id) => p.evaluate((i) => void window.__nde.reg.run(i), id);
  const sess = "[role=dialog]:has(h2:has-text('Open session'))";
  const saveDlg = "[role=dialog]:has(h2:has-text('Save session'))";
  const recentDlg = "[role=dialog]:has(h2:has-text('Recent sessions'))";
  const alert = ".dialog[role=alertdialog]";
  const calls = () => p.evaluate(() => window.__nde.backend.calls.slice());
  // (A sort puts the tab in "changed" state, so Close may ask: Don't save.)
  const closeOne = async () => {
    await run("file.close");
    await wait(300);
    if (await p.isVisible(alert)) {
      await p.getByRole("button", { name: "Don't save" }).click();
      await wait(300);
    }
  };
  // Replace asks "Save changes?" for a tab that is changed: answer Don't save while the load runs.
  const dismissAsks = async (ms) => {
    for (let t = 0; t < ms; t += 300) {
      if (await p.isVisible(alert)) await p.getByRole("button", { name: "Don't save" }).click();
      await wait(300);
    }
  };
  const closeAll = async () => {
    for (let i = await tabs(); i > 0; i--) await closeOne();
  };

  // ---- open 3 files and give them some state ----
  await p.evaluate(async () => {
    const n = window.__nde;
    const be = n.backend;
    const list = (await be.recentFiles()).items.slice(0, 3);
    for (const r of list) {
      const o = await be.openRecent(r.id);
      n.addTab(o.doc);
    }
  });
  await wait(1500);
  ok((await tabs()) === 3, "3 files are open");
  await p.evaluate(() => {
    const n = window.__nde;
    const [a, c, d] = n.tabs;
    a.frozenRows = 2;
    a.columns.setWidth(2, 222);
    a.columns.setWidth(3, 0);
    c.filter = { columns: [{ col: 3, rule: { type: "values", values: ["madeupvalue"], blanks: false } }], keep_first: false };
    d.sort = { keys: [{ col: 1, descending: true }], keep_first: false };
    n.activate(0);
  });
  await wait(400);
  await p.evaluate(() => window.__nde.grid.select({ row: 5, col: 2 }, { row: 7, col: 3 }));
  await wait(300);

  // ---- save: the unsaved-changes question first ----
  await p.evaluate(() => { window.__nde.tabs[1].info.modified = true; });
  await run("file.sessionSave");
  await wait(400);
  ok(await p.isVisible(alert), "unsaved changes: the question comes first");
  const q = (await p.textContent(alert)) ?? "";
  ok(/Save the files first/.test(q) && /Save the session anyway/.test(q) && /Cancel/.test(q), "it offers Save the files first / Save the session anyway / Cancel");
  await p.screenshot({ path: path.join(out, "sessions-unsaved.png") });
  await p.getByRole("button", { name: "Cancel" }).click();
  await wait(300);
  ok(!(await calls()).some((c) => c.startsWith("namedSessionSave")), "Cancel saves nothing");
  await p.evaluate(() => { window.__nde.tabs[1].info.modified = false; });
  await run("file.sessionSave");
  await wait(500);
  ok(await p.isVisible(saveDlg), "the save box opens");
  const boxText = (await p.textContent(saveDlg)) ?? "";
  ok(/Leave out filters and rules \(layout only\)/.test(boxText) && /no typed filter text or column titles are kept/.test(boxText), "layout-only tick with its note");
  ok(/Update this session when I quit/.test(boxText) && /Tabs you close are left out next time/.test(boxText), "update-on-quit tick with its note");
  ok(!(await p.locator(`${saveDlg} details`).evaluate((e) => e.open)), "the ticks sit under a collapsed More options");
  await p.click(`${saveDlg} summary`);
  ok(!(await p.isChecked(`${saveDlg} input[type=checkbox] >> nth=0`)) && !(await p.isChecked(`${saveDlg} input[type=checkbox] >> nth=1`)), "both ticks start off");
  await p.screenshot({ path: path.join(out, "sessions-save.png") });
  await p.fill(`${saveDlg} input[type=text]`, "Work");
  await p.click(`${saveDlg} button.primary`);
  await wait(700);
  ok(/Saved Work\.ndsession: 3 tabs/.test(await status()), `status shows the summary (${await status()})`);
  ok(/Session: Work\.ndsession/.test(await status()), "the status bar shows the session in use");
  ok((await calls()).includes("namedSessionSave:3:full:new:Work"), "all 3 tabs, full view");
  const kept = await p.evaluate(() => JSON.stringify(window.__nde.backend.sessionFiles.get("Work.ndsession")));
  ok(/madeupvalue/.test(kept), "filters keep the typed text (not layout only)");
  ok(/"top":0/.test(kept) && /"blocks":\[\[5,2,3,2\]\]/.test(kept), "selection block and scroll place are saved");

  // ---- close all, open the session: the list first ----
  await closeAll();
  ok((await tabs()) === 0, "all tabs closed");
  await p.keyboard.press("Control+Alt+o");
  await wait(600);
  ok(await p.isVisible(sess), "Ctrl+Alt+O shows the session list");
  ok((await tabs()) === 0 && !(await calls()).some((c) => c.startsWith("namedSessionOpenTab")), "nothing opened yet");
  const rowsN = await p.$$eval(`${sess} li`, (e) => e.length);
  const ticks = await p.$$eval(`${sess} li input[type=checkbox]`, (e) => e.map((x) => x.checked));
  ok(rowsN === 3 && ticks.every(Boolean), "3 rows, all ticked");
  ok(!(await p.isVisible(`${sess} input[type=radio]`)), "no Replace/Add question when no tab is open");
  await p.screenshot({ path: path.join(out, "sessions-open.png") });
  // Cancel leaves no trace.
  await p.keyboard.press("Escape");
  await wait(300);
  ok(!(await p.isVisible(sess)) && (await tabs()) === 0 && (await calls()).includes("namedSessionCancel"), "Esc cancels: no tab opened, the app was told");
  await run("file.sessionOpen");
  await wait(500);
  await p.click(`${sess} button.primary`);
  await wait(2500);
  ok((await tabs()) === 3, "Open: 3 tabs are back");
  const st = await p.evaluate(() => {
    const [a, c, d] = window.__nde.tabs;
    return { frozen: a.frozenRows, w2: a.columns.width(2), hid3: a.columns.isHidden(3), filter: JSON.stringify(c.filter), sort: JSON.stringify(d.sort), active: window.__nde.tabs.indexOf(window.__nde.tab), cell: [window.__nde.tab.cell.row, window.__nde.tab.cell.col], areas: window.__nde.tab.areas };
  });
  ok(st.frozen === 2, "tab 1: frozen rows came back");
  ok(Math.round(st.w2) === 222 && st.hid3, "tab 1: column width and hidden column came back");
  ok(/madeupvalue/.test(st.filter), "tab 2: the filter came back");
  ok(/"descending":true/.test(st.sort), "tab 3: the sort came back");
  ok(st.active === 0, "the tab that was in front is in front");
  ok(st.areas.length === 1 && st.areas[0].row === 5 && st.areas[0].rows === 3 && st.areas[0].col === 2 && st.areas[0].cols === 2, `the selection came back (${JSON.stringify(st.areas)})`);
  ok(/Opened 3 files/.test(await status()), `summary line (${await status()})`);
  ok(/Session: Work\.ndsession/.test(await status()), "the session is in use again");
  ok((await calls()).includes("namedSessionFinish:true"), "the load was finished");
  await p.screenshot({ path: path.join(out, "sessions-loaded.png") });

  // ---- Replace / Add with tabs open ----
  await run("file.sessionOpen");
  await wait(500);
  ok(await p.isVisible(`${sess} input[type=radio][value=replace]`), "tabs open: Replace open tabs / Add to open tabs are asked");
  ok(await p.isChecked(`${sess} input[type=radio][value=replace]`), "Replace is the default");
  await p.click(`${sess} input[type=radio][value=replace]`);
  await p.click(`${sess} button.primary`);
  await dismissAsks(3600);
  ok((await tabs()) === 3, "Replace: 3 tabs, the old ones closed");
  await closeOne();
  ok((await tabs()) === 2, `one tab closed (${await tabs()}; ${await status()}; dialogs ${await p.locator("[role=dialog],[role=alertdialog]").allTextContents()})`);
  await run("file.sessionOpen");
  await wait(500);
  const status2 = await p.$$eval(`${sess} li`, (e) => e.map((x) => x.dataset.status));
  ok(status2.filter((s) => s === "open").length === 2, `rows already open are marked (${status2})`);
  await p.click(`${sess} input[type=radio][value=add]`);
  await p.click(`${sess} button.primary`);
  await dismissAsks(2400);
  ok((await tabs()) === 3, "Add: the missing tab is added to the open ones");
  await run("file.sessionOpen");
  await wait(400);
  ok(await p.isChecked(`${sess} input[type=radio][value=add]`), "the choice is remembered");
  await p.keyboard.press("Escape");
  await wait(300);

  // ---- changed file, missing file with Find it ----
  await closeAll();
  const paths = await p.evaluate(() => [...window.__nde.backend.sessionFiles.get("Work.ndsession").tabs.map((t) => t.path)]);
  await p.evaluate(([a, c]) => {
    window.__nde.backend.sessionChanged.add(a);
    window.__nde.backend.sessionGone.add(c);
    window.__nde.backend.sessionFindPath = "C:/Made/found.csv";
  }, [paths[0], paths[1]]);
  await run("file.sessionOpen");
  await wait(500);
  const words = (await p.textContent(`${sess} ul`)) ?? "";
  ok(/changed since/.test(words) && /missing/.test(words), "the list says changed since / missing");
  ok(await p.isVisible(`${sess} button:has-text('Find it')`), "a missing file has Find it…");
  const ticks2 = await p.$$eval(`${sess} li input[type=checkbox]`, (e) => e.map((x) => x.checked));
  ok(JSON.stringify(ticks2) === "[true,false,true]", `missing rows cannot be ticked (${ticks2})`);
  await p.screenshot({ path: path.join(out, "sessions-missing.png") });
  await p.click(`${sess} button:has-text('Find it')`);
  await wait(500);
  ok(!(await p.isVisible(`${sess} button:has-text('Find it')`)), "Find it replaced the missing file");
  await p.click(`${sess} button.primary`);
  await wait(2500);
  ok((await tabs()) === 3, "all 3 open after Find it");
  ok(/Changed since the session was saved/.test(await status()), `the summary names the changed file (${await status()})`);
  ok((await calls()).some((c) => c.startsWith("hideRuns")) === false, "no hand-hidden rows were put back on a changed file");

  // ---- a network file is never ticked for you ----
  await closeAll();
  await p.evaluate(async () => {
    const be = window.__nde.backend;
    const a = await be.newDocument();
    be.docs.get(a.id).info.path = "C:/Made/local.csv";
    be.docs.get(a.id).info.name = "local.csv";
    const n = await be.newDocument();
    be.docs.get(n.id).info.path = "//server/share/net.csv";
    be.docs.get(n.id).info.name = "net.csv";
    window.__nde.addTab(be.docs.get(a.id).info);
    window.__nde.addTab(be.docs.get(n.id).info);
  });
  await wait(600);
  await p.evaluate(() => { window.__nde.backend.sessionDialogName = "Net.ndsession"; });
  await run("file.sessionSaveAs");
  await wait(400);
  await p.fill(`${saveDlg} input[type=text]`, "Work");
  await p.click(`${saveDlg} button.primary`);
  await wait(400);
  ok(await p.isVisible(alert) && /already exists/.test((await p.textContent(alert)) ?? ""), "an existing name asks before replacing");
  await p.locator(`${alert} button:has-text("Cancel")`).click();
  await wait(300);
  await p.fill(`${saveDlg} input[type=text]`, "a/b");
  await p.click(`${saveDlg} button.primary`);
  await wait(300);
  ok(/plain name/.test((await p.textContent(saveDlg)) ?? ""), "a bad name is explained under the box");
  await p.fill(`${saveDlg} input[type=text]`, "Net");
  await p.click(`${saveDlg} button.primary`);
  await wait(500);
  ok(/Saved Net\.ndsession: 2 tabs/.test(await status()), `Save session as… saved a second session (${await status()})`);
  await closeAll();
  await p.evaluate(() => { window.__nde.backend.sessionPick = "Net.ndsession"; });
  await run("file.sessionOpen");
  await wait(500);
  const netTicks = await p.$$eval(`${sess} li input[type=checkbox]`, (e) => e.map((x) => x.checked));
  ok(JSON.stringify(netTicks) === "[true,false]", `the network row starts unticked (${netTicks})`);
  ok(/Network file, not checked/.test((await p.textContent(`${sess} ul`)) ?? ""), "it says Network file, not checked");
  await p.click(`${sess} button.primary`);
  await wait(1500);
  ok((await tabs()) === 1, "only the ticked local file opened");
  await p.evaluate(() => { window.__nde.backend.sessionPick = null; });

  // ---- Close session ----
  await run("file.sessionClose");
  await wait(300);
  ok(!/Session: /.test(await status()), "Close session: the status bar no longer shows a session");
  ok((await tabs()) === 1, "the tab stays open");

  // ---- a session handed in by Windows shows the list only ----
  await closeAll();
  await p.evaluate(() => window.__nde.backend.sessionArrives("Work.ndsession"));
  await wait(700);
  ok(await p.isVisible(sess), "a session handed in by Windows shows its list");
  ok((await tabs()) === 0, "and opens nothing by itself");
  await p.keyboard.press("Escape");
  await wait(300);

  // ---- Recent sessions ----
  await run("file.recentSessions");
  await wait(600);
  ok(await p.isVisible(recentDlg), "Recent sessions opens");
  const rs = () => p.$$eval(`${recentDlg} .sess-list li`, (e) => e.length);
  ok((await rs()) === 2, `2 sessions listed (${await rs()})`);
  await p.screenshot({ path: path.join(out, "sessions-recent.png") });
  const box = `${recentDlg} .sess-search`;
  await p.fill(box, "net");
  await wait(500);
  ok((await rs()) === 1, "search by name");
  await p.fill(box, "has:local.csv");
  await wait(500);
  ok((await rs()) === 1 && /Net\.ndsession/.test((await p.textContent(`${recentDlg} .sess-list`)) ?? ""), "has:local.csv finds the session holding it");
  await p.fill(box, "tabs:>2");
  await wait(500);
  ok((await rs()) === 1 && /Work/.test((await p.textContent(`${recentDlg} .sess-list`)) ?? ""), "tabs:>2 finds the 3-tab session");
  await p.fill(box, "tabs:>9");
  await wait(500);
  ok((await rs()) === 0, "tabs:>9 finds none");
  await p.click(`${recentDlg} button[aria-label='Search help']`);
  const tip = (await p.textContent(`${recentDlg} [role=note]`)) ?? "";
  ok(/has:/.test(tip) && /tabs:>5/.test(tip), "the ? help lists has: and tabs:");
  await p.click(`${recentDlg} button[aria-label='Search help']`);
  await p.fill(box, "");
  await wait(500);
  await p.click(`${recentDlg} .sess-list li:nth-child(2) button[aria-label^='Files in']`);
  await wait(300);
  ok(((await p.textContent(`${recentDlg} .sess-list li:nth-child(2) .first`)) ?? "").includes(".csv"), "the arrow shows the session's files");
  await p.click(`${recentDlg} .sess-list li:nth-child(2)`, { button: "right" });
  await p.click(".recent-menu [role=menuitem]:has-text('Pin to top')");
  await wait(500);
  ok(await p.isVisible(`${recentDlg} .sess-list li:first-child .pin`), "Pin to top puts a ★ on it");
  await p.click(`${recentDlg} .sess-list li:first-child`, { button: "right" });
  await p.click(".recent-menu [role=menuitem]:has-text('Rename')");
  await wait(300);
  await p.keyboard.type("x/y");
  await p.keyboard.press("Enter");
  await wait(500);
  ok(/plain name/.test(await status()), `Rust's rename error is shown (${await status()})`);
  // Double-click loads to the list.
  await p.dblclick(`${recentDlg} .sess-list li:first-child label`);
  await wait(700);
  ok(await p.isVisible(sess) && !(await p.isVisible(recentDlg)), "double-click goes to the session list, not straight to opening");
  ok((await tabs()) === 0, "nothing opened");
  await p.keyboard.press("Escape");
  await wait(300);
  await run("file.recentSessions");
  await wait(500);
  await p.click(`${recentDlg} .sess-list li:first-child input`);
  await p.click(`${recentDlg} button:has-text('Remove from list')`);
  await wait(500);
  ok((await rs()) === 1, "Remove from list takes a ticked session off");
  await p.click(`${recentDlg} button:has-text('Forget all')`);
  await wait(300);
  ok(/pinned ones too/.test((await p.textContent(alert)) ?? "" ), "Forget all says pinned ones go too");
  await p.getByRole("button", { name: "Forget all", exact: true }).click();
  await wait(500);
  ok(/No recent sessions yet/.test((await p.textContent(recentDlg)) ?? ""), "Forget all empties the list");
  await p.keyboard.press("Escape");

  // ---- undo history kept after closing ----
  await closeAll();
  await p.evaluate(async () => {
    const n = window.__nde;
    const r = (await n.backend.recentFiles()).items[0];
    const o = await n.backend.openRecent(r.id);
    n.addTab(o.doc);
  });
  await wait(800);
  await p.evaluate(() => { window.__nde.tab.info.can_undo = true; });
  await closeOne();
  ok((await calls()).some((c) => c.startsWith("journalKeep:")), "closing a saved tab with history keeps its undo history");
  await p.evaluate(async () => {
    const n = window.__nde;
    const r = (await n.backend.recentFiles()).items[0];
    const o = await n.backend.openRecent(r.id);
    n.addTab(o.doc);
  });
  await wait(500);
  await p.evaluate(() => { window.__nde.backend.journalFail = "The kept undo history could not be read."; });
  await run("file.clearUndo");
  await wait(400);
  ok((await calls()).some((c) => c.startsWith("journalClear:")), "Clear undo history is a command (Alt+Q, tab right-click)");

  // ---- quit with 4+ tabs asks about a session ----
  const askDlg = ".dialog[role=alertdialog]:has(h2:has-text('Save these tabs as a session?'))";
  const quitCalls = async () => (await calls()).filter((c) => c.startsWith("quitApp")).length;
  if (await p.isVisible(recentDlg)) await p.click(`${recentDlg} button:has-text('Cancel')`);
  await wait(300);
  await closeAll();
  await run("file.sessionClose");
  await p.evaluate(async () => {
    const n = window.__nde;
    n.prefs.data.askSessionOnQuit = true;
    const list = (await n.backend.recentFiles()).items.slice(0, 4);
    for (const r of list) n.addTab((await n.backend.openRecent(r.id)).doc);
  });
  await wait(1500);
  const four = await tabs();
  ok(four === 4, `4 files are open for the quit test (${four})`);
  await run("file.quit");
  await wait(500);
  ok(await p.isVisible(askDlg), "quit with 4 tabs asks to save a session");
  ok(/You have 4 tabs open\. A session lets you open them all again later\./.test((await p.textContent(askDlg)) ?? ""), "the question says how many tabs");
  await p.keyboard.press("Escape");
  await wait(400);
  ok(!(await p.isVisible(askDlg)) && (await quitCalls()) === 0 && (await tabs()) === 4, "Esc (Cancel) keeps the app open");
  await run("file.quit");
  await wait(500);
  await p.getByRole("button", { name: "Don't save" }).click();
  await wait(600);
  ok((await quitCalls()) === 1, "Don't save continues the quit");
  await run("file.quit");
  await wait(500);
  await p.locator(`${askDlg} input[type=checkbox]`).check();
  await p.locator(`${askDlg} button:has-text('Cancel')`).click();
  await wait(400);
  ok(await p.evaluate(() => window.__nde.prefs.data.askSessionOnQuit), "Cancel with Don't ask again ticked leaves the setting on");
  await run("file.quit");
  await wait(500);
  await p.locator(`${askDlg} input[type=checkbox]`).check();
  await p.getByRole("button", { name: "Don't save" }).click();
  await wait(600);
  ok(!(await p.evaluate(() => window.__nde.prefs.data.askSessionOnQuit)), "Don't ask again turns the setting off");
  const q0 = await quitCalls();
  await run("file.quit");
  await wait(600);
  ok(!(await p.isVisible(askDlg)) && (await quitCalls()) === q0 + 1, "with the setting off, quit does not ask");
  // Save session: box, saved, then quit goes on and the unsaved question lists only what is still unsaved.
  await p.evaluate(() => {
    const n = window.__nde;
    n.prefs.data.askSessionOnQuit = true;
    n.backend.sessionDialogName = "Quit.ndsession";
    for (const t of n.tabs.slice(0, 2)) { t.info.modified = true; n.backend.docs.get(t.id).info.modified = true; }
  });
  const modNames = await p.evaluate(() => window.__nde.tabs.slice(0, 2).map((t) => t.info.name));
  await run("file.quit");
  await wait(500);
  await p.getByRole("button", { name: "Save session" }).first().click();
  await wait(500);
  // The "save the files first?" question of Save session runs as today: keep the files as they are.
  await p.getByRole("button", { name: /Save the session anyway/ }).click();
  await wait(500);
  ok(await p.isVisible(saveDlg), "Save session opens the Save session box");
  await p.locator(`${saveDlg} button:has-text('Cancel')`).last().click();
  await wait(500);
  ok((await quitCalls()) === q0 + 1 && (await tabs()) === 4 && !(await p.isVisible(saveDlg)), `Cancelling the box returns to the app (${await quitCalls()} ${q0} ${await tabs()} ${await p.isVisible(saveDlg)} ${await p.isVisible(askDlg)})`);
  await run("file.quit");
  await wait(500);
  await p.getByRole("button", { name: "Save session" }).first().click();
  await wait(500);
  await p.getByRole("button", { name: /Save the session anyway/ }).click();
  await wait(500);
  await p.locator(`${saveDlg} input[type=text]`).first().fill("Quit");
  await p.locator(`${saveDlg} button:has-text('Save')`).last().click();
  await wait(800);
  ok((await calls()).some((c) => c.startsWith("namedSessionSave:4") && c.includes(":Quit")), "the session was saved from the box");
  const unsaved = (await p.isVisible(alert)) ? ((await p.textContent(alert)) ?? "") : "";
  ok(modNames.every((n) => unsaved.includes(n)) && /2 files have unsaved changes/.test(unsaved), `then the unsaved-files question lists the 2 still-unsaved tabs (${unsaved.slice(0, 120)})`);
  await p.getByRole("button", { name: "Cancel" }).click();
  await wait(300);
  // A session in use that already holds these files in this order: no question.
  await p.evaluate(() => { for (const t of window.__nde.tabs) { t.info.modified = false; window.__nde.backend.docs.get(t.id).info.modified = false; } });
  const q1 = await quitCalls();
  await run("file.quit");
  await wait(600);
  ok(!(await p.isVisible(askDlg)) && (await quitCalls()) === q1 + 1, "no question when the session in use already holds the same files");
  // Only the second window closing never asks.
  const p2 = await p.context().newPage();
  await p2.goto(url + (url.includes("?") ? "&" : "?") + "window=2");
  await p2.waitForTimeout(1200);
  const p2err = await p2.evaluate(async () => {
    try {
      const n = window.__nde;
      n.prefs.data.askSessionOnQuit = true;
      for (const r of (await n.backend.recentFiles()).items.slice(0, 4)) n.addTab((await n.backend.openRecent(r.id)).doc);
      return "";
    } catch (e) {
      return JSON.stringify(e);
    }
  });
  if (p2err) console.log("second window setup:", p2err);
  await p2.waitForTimeout(1200);
  await p2.evaluate(() => void window.__nde.reg.run("file.quit"));
  await p2.waitForTimeout(600);
  ok(!(await p2.isVisible(askDlg)), "closing the second window never asks (the stub cannot open files there; the 4-tab case is in the unit test)");
  await p2.close();

  // ---- Alt+Q finds the commands ----
  for (const [q, name] of [["open session", "Open session"], ["save session", "Save session"], ["recent sessions", "Recent sessions"]]) {
    await p.keyboard.press("Alt+q");
    await p.keyboard.type(q);
    await wait(250);
    const found = await p.$$eval("#command-results [role=option]", (e) => e.slice(0, 4).map((x) => x.textContent));
    ok(found.some((t) => t.includes(name)), `Alt+Q "${q}" finds ${name}`);
    await p.keyboard.press("Escape");
  }

  ok(errors.length === 0, `no page errors ${errors.join("; ")}`);
  await b.close();
  console.log(failed ? `${failed} FAILED` : "ALL PASS");
  process.exit(failed ? 1 : 0);
})();
