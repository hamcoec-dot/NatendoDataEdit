// UI test of "Put the result in a new tab": a join with columns picked from each file, then Remove duplicates,
// Split into rows, Choose and order columns and Append. The tab started from never changes. Made-up data.
// Then "Open as a new tab" on each report.
// Run: (cd ui && npx vite --port 5208 --strictPort) then
// NODE_PATH=<folder with playwright> node scripts/ui-newtab.cjs [screenshot dir] [url]
const { chromium } = require("playwright");
const fs = require("fs");
const path = require("path");
const out = process.argv[2];
const url = process.argv[3] || "http://localhost:5208";
const TAB = String.fromCharCode(9);
const NL = String.fromCharCode(10);
(async () => {
  if (out) fs.mkdirSync(out, { recursive: true });
  const b = await chromium.launch({ channel: "msedge" });
  const ctx = await b.newContext({ viewport: { width: 1360, height: 900 }, permissions: ["clipboard-read", "clipboard-write"] });
  const p = await ctx.newPage();
  const errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  let failed = 0;
  const ok = (cond, msg) => {
    if (!cond) failed++;
    console.log(`${cond ? "PASS" : "FAIL"} ${msg}`);
  };
  const wait = (ms = 400) => p.waitForTimeout(ms);
  const shot = async (name) => out && p.screenshot({ path: path.join(out, `${name}.png`) });
  const paste = async (rows) => {
    await p.keyboard.press("Control+n");
    await wait(800);
    await p.evaluate(async (t) => {
      window.__nde.grid.select({ row: 0, col: 0 }, { row: 0, col: 0 });
      window.__nde.grid.focus();
      await navigator.clipboard.writeText(t);
    }, rows.map((r) => r.join(TAB)).join(NL) + NL);
    await p.keyboard.press("Control+v");
    await wait(900);
    await p.evaluate(() => {
      window.__nde.tab.header = true;
      window.__nde.tab.bump();
    });
    await wait();
  };
  /** The active tab's cells. */
  const grid = () =>
    p.evaluate(async () => {
      const t = window.__nde.tab;
      const m = window.__nde.backend;
      const d = m.get(t.id);
      return m.table(d);
    });
  // By document, not place: new tabs go in beside the one they came from.
  const idAt = (k) => p.evaluate((i) => window.__nde.tabs[i].id, k);
  const tabState = (id) =>
    p.evaluate((k) => {
      const t = window.__nde.tabs.find((x) => x.id === k);
      const m = window.__nde.backend;
      const d = m.get(t.id);
      return JSON.stringify([m.table(d), d.undo.length, t.info.modified, t.header]);
    }, id);
  const count = () => p.evaluate(() => window.__nde.tabs.length);
  const activate = async (i) => {
    await p.evaluate((k) => window.__nde.activate(k), i);
    await wait();
  };
  const run = async (id) => {
    await p.evaluate((c) => window.__nde.reg.run(c), id);
    await wait(700);
  };
  const tick = () => p.getByTestId("new-tab").check();
  const said = async (re) => re.test(await p.locator("body").innerText());

  await p.goto(url);
  await paste([
    ["id", "city", "note"],
    ["1", "Testville", "a;b"],
    ["2", "Sampleton", "c"],
    ["1", "Testville", "a;b"],
  ]);
  await paste([
    ["id", "City", "score"],
    ["1", "Mockburg", "10"],
    ["3", "Fakeford", "30"],
  ]);
  const left = (await count()) - 2;
  const right = left + 1;
  await activate(left);
  const ids = [await idAt(left), await idAt(right)];
  const was = [await tabState(ids[0]), await tabState(ids[1])];
  const unchanged = async (msg) => {
    const now = [await tabState(ids[0]), await tabState(ids[1])];
    ok(now[0] === was[0] && now[1] === was[1], `${msg}: both source tabs are as they were`);
    if (now[0] !== was[0]) console.log(was[0], now[0]);
  };

  // ---- join ----
  await run("data.join");
  ok(!(await p.getByTestId("new-tab").isChecked()), "the tick box starts off");
  const other = p.getByRole("combobox", { name: /^Other table/ }).first();
  await other.selectOption(String(ids[1]));
  await tick();
  await wait();
  const mine = p.getByRole("group", { name: "From this file" });
  const theirs = p.getByRole("group", { name: /^From (?!this file)/ });
  const join = p.getByRole("button", { name: "Join", exact: true });
  ok((await mine.locator("input[type=checkbox]:checked").count()) === 0 && (await theirs.locator("input:checked").count()) === 0, "nothing is ticked to start");
  ok(await join.isDisabled(), "Join is off until a column is ticked");
  ok((await p.getByRole("option", { name: /overwrite/i }).count()) === 0, "no overwrite choice");
  await mine.getByRole("searchbox").fill("ci");
  await mine.getByRole("button", { name: "Select all", exact: true }).click();
  await mine.getByRole("searchbox").fill("");
  ok((await mine.locator("input[type=checkbox]:checked").count()) === 1, "Select all ticks what the search shows");
  await theirs.getByRole("button", { name: "Select all", exact: true }).click();
  await theirs.getByRole("checkbox", { name: "id" }).uncheck();
  await wait(800);
  const order = await p.getByTestId("new-columns").innerText();
  ok(order.endsWith("city | City (other) | score"), `the order is shown (${order})`);
  ok(!(await join.isDisabled()), "Join is on");
  await shot("join-dialog");
  const n = await count();
  await join.click();
  await wait(1500);
  ok((await count()) === n + 1, "a new tab");
  const j = await grid();
  ok(JSON.stringify(j.slice(0, 3)) === JSON.stringify([["city", "City (other)", "score"], ["Testville", "Mockburg", "10"], ["Sampleton", "", ""]]), `the ticked columns of each file (${JSON.stringify(j.slice(0, 3))})`);
  const made = await p.evaluate(() => ({ name: window.__nde.tab.info.name, modified: window.__nde.tab.info.modified, path: window.__nde.tab.info.path, header: window.__nde.tab.header, undo: window.__nde.tab.info.can_undo }));
  ok(/\(joined\)/.test(made.name) && made.modified && !made.path && made.header && !made.undo, `named, unsaved, titles, nothing to undo (${JSON.stringify(made)})`);
  ok(await said(/The tab you started from is unchanged/), "the status line says so");
  await shot("join-result");
  await activate(left);
  await unchanged("join");

  // ---- remove duplicates ----
  const dedupe = async (col) => {
    await activate(left);
    await run("data.removeDuplicates");
    await p.getByRole("dialog").getByRole("checkbox", { name: col, exact: true }).check();
    await tick();
    await p.getByRole("button", { name: "OK", exact: true }).click();
    await wait(1200);
  };
  let before = await count();
  await dedupe("id");
  ok((await count()) === before + 1 && (await grid()).length === 3, "remove duplicates into a new tab");
  await activate(left);
  await unchanged("remove duplicates");

  // ---- split into rows ----
  await p.evaluate(() => window.__nde.grid.select({ row: 1, col: 2 }, { row: 1, col: 2 }));
  await run("data.splitRows");
  await p.getByRole("dialog").getByRole("combobox").last().selectOption({ label: "Semicolon" }).catch(() => {});
  await tick();
  before = await count();
  await p.getByRole("button", { name: "OK", exact: true }).click();
  await wait(1200);
  const split = (await count()) === before + 1;
  ok(split || (await said(/no new tab was made/)), `split into rows: a tab, or why not (${split})`);
  await activate(left);
  await unchanged("split into rows");

  // ---- choose and order columns ----
  await run("data.arrange");
  await tick();
  await p.getByRole("button", { name: "OK", exact: true }).click();
  await wait(1200);
  await activate(left);
  await unchanged("choose columns");

  // ---- append ----
  await run("data.append");
  await p.getByRole("combobox", { name: /^Other table/ }).first().selectOption(String(ids[1]));
  await tick();
  await shot("append-dialog");
  before = await count();
  await p.getByRole("button", { name: "Append", exact: true }).click();
  await wait(1500);
  ok((await count()) === before + 1 && (await grid()).length === 6, "append into a new tab");
  await activate(left);
  await unchanged("append");

  // ---- nothing to do ----
  before = await count();
  await paste([["id"], ["1"], ["2"]]);
  before = await count();
  await run("data.removeDuplicates");
  await p.getByRole("dialog").getByRole("checkbox", { name: "id", exact: true }).check();
  await tick();
  await p.getByRole("button", { name: "OK", exact: true }).click();
  await wait(1200);
  ok((await count()) === before && (await said(/No duplicates found, so no new tab was made/)), "nothing to do: no tab, and it says why");

  // ---- "Open as a new tab" on each report ----
  const dlg = p.getByRole("dialog");
  const open = async (name, rows) => {
    await p.evaluate(([n, r]) => window.__nde.addTab(window.__nde.backend.mockFileTab(n, r)), [name, rows]);
    await wait(900);
    const yes = await p.$('button:has-text("Yes, column names")');
    if (yes) await yes.click();
    await p.evaluate(() => {
      window.__nde.tab.header = true;
      window.__nde.tab.bump();
    });
    await wait();
    return p.evaluate(() => window.__nde.tab.id);
  };
  /** Press the button: one more tab, the shown one and the report left as they were. */
  const toTab = async (what, columns, scope = dlg) => {
    const src = await p.evaluate(() => window.__nde.tab.id);
    const was = await tabState(src);
    const n = await count();
    await scope.getByRole("button", { name: "Open as a new tab" }).click();
    await wait(900);
    const made = await p.evaluate(() => {
      const t = window.__nde.tabs[window.__nde.tabs.length - 1];
      return { name: t.info.name, table: window.__nde.backend.table(window.__nde.backend.get(t.id)), header: t.header };
    });
    const note = await scope.getByTestId("report-made").textContent().catch(() => "");
    ok((await count()) === n + 1 && made.header && made.table.length > 1 && made.table[0].join("|").startsWith(columns), `${what}: new tab "${made.name}" (${made.table[0].join("|")})`);
    ok(note.includes(made.name), `${what}: it says where the list went`);
    ok((await scope.getByRole("button", { name: "Open as a new tab" }).count()) === 1, `${what}: the report is still on screen`);
    ok((await p.evaluate(() => window.__nde.tab.id)) === src && (await tabState(src)) === was, `${what}: the tab and its report stay as they were`);
  };
  const close = async () => {
    await p.keyboard.press("Escape");
    await wait();
  };

  const src = await open("people.csv", [["id", "name", "city"], ["1", "Ann Test", "Mockburg"], ["2", "Bo  Test", "Mockburg"], ["3", "", "Sampleton"], ["4", "Di Test", "Sampleton"]]);
  const newer = await open("newer.csv", [["id", "name", "city"], ["1", "Anne Test", "Mockburg"]]);
  const goSrc = async () => activate(await p.evaluate((k) => window.__nde.tabs.findIndex((t) => t.id === k), src));
  await goSrc();

  await run("tools.searchFolder");
  await dlg.getByRole("button", { name: "Choose folder…" }).click();
  await dlg.getByRole("textbox", { name: "Find" }).fill("Test");
  await dlg.getByRole("button", { name: "Search", exact: true }).click();
  await wait();
  await toTab("folder search", "File|Row|Column|Text");
  await shot("report-folder");
  await close();

  await run("find.find");
  await p.getByRole("textbox", { name: "Find", exact: true }).fill("Mockburg");
  await p.getByRole("button", { name: "Find all", exact: true }).click();
  await wait();
  await toTab("find all", "File|Row|Column|Text", p.locator(".results"));
  ok((await p.locator(".results .where").count()) > 0, "find all: the hit list is still there");
  await shot("report-find");
  await close();

  await run("data.checks");
  await dlg.getByRole("button", { name: "Add a check", exact: true }).click();
  await dlg.getByRole("combobox", { name: "Column", exact: true }).first().selectOption("1");
  await dlg.getByRole("button", { name: "Run checks" }).click();
  await wait();
  await toTab("data checks", "Row|Column|Rule|Value");
  await shot("report-checks");
  await dlg.getByRole("button", { name: "Cancel", exact: true }).click();
  await wait();

  await run("data.profile");
  await wait();
  await toTab("column profile", "Section|Item|Count|Example");
  await close();

  await p.evaluate(async () => {
    const t = window.__nde.tab;
    await window.__nde.backend.checkpointAdd(t.id, "begin");
    t.update(await window.__nde.backend.setCells(t.id, [[1, 2, "Newtown"]]), true);
  });
  await run("edit.changes");
  await toTab("list of my changes", "Change|Row now");
  await close();
  await run("edit.sinceCheckpoint");
  await wait();
  await toTab("since a checkpoint", "Row now|Column|Was|Now");
  await close();

  await open("zips.csv", [["zip", "city"], ["1", "Mockburg"], ["1", "Mockburg"], ["2", "Sampleton"], ["2", "Sampleton"], ["3", "Mockburg"], ["3", "Mockburg"]]);
  await run("data.relations");
  await dlg.getByRole("button", { name: "Select all", exact: true }).click();
  await dlg.getByRole("spinbutton").fill("80");
  await dlg.getByRole("button", { name: "Find", exact: true }).click();
  await wait(900);
  if (await dlg.getByRole("button", { name: "Open as a new tab" }).count()) await toTab("relationships", "Column|Other column");
  else ok(false, "relationships: nothing found to open");
  await close();
  await goSrc();

  await open("odd.csv", [["id", "word"], ["1", "a" + String.fromCharCode(0x200b) + "b"], ["2", "c" + String.fromCharCode(0xa0) + "d"]]);
  await run("view.xrayReport");
  await p.getByTestId("xray-summary").waitFor({ timeout: 5000 });
  await toTab("x-ray", "Column|What|Cells");
  await close();
  await goSrc();

  const patchTo = await open("target.csv", [["id", "name"], ["1", "a"], ["2", "b"]]);
  const older = await open("older.csv", [["id", "name"], ["1", "a"], ["2", "b"]]);
  const later = await open("later.csv", [["id", "name"], ["1", "z"], ["3", "c"]]);
  await p.evaluate(async ([a, b]) => void (await window.__nde.backend.patchMake(a, b, { keys: [0], match_case: false, trim: false, leave_out: true }, ["C:", "Data", "fix.ndpatch"].join(String.fromCharCode(92)), null, true)), [older, later]);
  await activate(await p.evaluate((k) => window.__nde.tabs.findIndex((t) => t.id === k), patchTo));
  await run("data.patchApply");
  await dlg.getByRole("button", { name: "Choose the patch file…" }).click();
  await wait();
  const dry = dlg.getByRole("button", { name: "Check (dry run)" });
  if (await dry.count()) await dry.click();
  await wait(800);
  await shot("report-patch");
  await toTab("patch dry run", "Outcome|Kind");
  await close();

  await goSrc();
  await run("tools.updates");
  await dlg.getByRole("combobox").first().selectOption(String(newer));
  await dlg.getByRole("checkbox", { name: "id", exact: true }).check();
  await dlg.getByRole("button", { name: "Compare", exact: true }).click();
  await wait();
  await toTab("changes from a newer file", "Change|Row here");
  await close();

  await run("data.match");
  await dlg.getByRole("button", { name: /^Find/ }).click();
  await wait();
  await toTab("match people", "Score|Row here|Row there");
  await shot("report-match");
  await close();

  await goSrc();
  await run("data.contractMake");
  await wait();
  await p.fill('input[aria-label="Contract name"]', "Made-up contract");
  await p.fill('input[aria-label="File-name pattern"]', "people*.csv");
  await p.click('[role="dialog"] button.primary');
  await wait();
  await open("people_next.csv", [["id", "full_name", "city", "extra"], ["9", "Zed Test", "Mockburg", "x"]]);
  await wait(900);
  await p.click('[data-testid="contract-banner"] button:has-text("Review")');
  await wait();
  await toTab("contract findings", "Area|Column|Finding|Count", p.getByTestId("contract-panel"));
  await shot("report-contract");

  // A result of an encrypted file's tab: its own Save asks before writing a readable file.
  await p.evaluate(() => {
    const m = window.__nde.backend;
    const src = m.mockFileTab("sealed.csv", [["id", "city"], ["1", "Testville"]]);
    m.encryptedFrom.set(src.id, "C:/made-up/sealed.ndenc");
    window.__nde.addTab(src);
  });
  await wait(900);
  await run("data.counts");
  await wait(700);
  await run("file.save");
  ok(await said(/Keep it encrypted\?/), "a counts tab of an encrypted file asks before saving");
  await shot("encrypted-result-save");
  await p.keyboard.press("Escape");
  await wait();

  // ---- headerless source + headered other: optional header row ----
  const hLeft = await open("noheader.csv", [["1", "Testville"], ["2", "Sampleton"]]);
  await p.evaluate(() => {
    window.__nde.tab.header = false;
    window.__nde.tab.bump();
  });
  await wait();
  const hRight = await open("withheader.csv", [["id", "Column 1", "score"], ["1", "Mockburg", "10"]]);
  await activate(await p.evaluate((k) => window.__nde.tabs.findIndex((t) => t.id === k), hLeft));
  await run("data.join");
  await p.getByRole("combobox", { name: /^Other table/ }).first().selectOption(String(hRight));
  await tick();
  await wait();
  const hMine = p.getByRole("group", { name: "From this file" });
  const hTheirs = p.getByRole("group", { name: /^From (?!this file)/ });
  const addHdr = p.getByTestId("join-add-header");
  ok((await addHdr.count()) === 0, "add-header checkbox hidden until a brought-in column is ticked");
  await hMine.getByRole("checkbox", { name: "Column 1" }).check();
  await wait();
  ok((await addHdr.count()) === 0, "add-header checkbox still hidden with only this file's column ticked");
  await hTheirs.getByRole("checkbox", { name: "Column 1" }).check();
  await hTheirs.getByRole("checkbox", { name: "score" }).check();
  await wait();
  ok((await addHdr.count()) === 1 && !(await addHdr.isChecked()), "add-header checkbox shown and defaults off");
  const preOff = await p.getByTestId("new-columns").innerText();
  await addHdr.check();
  await wait();
  const preOn = await p.getByTestId("new-columns").innerText();
  ok(preOff.endsWith("Column 1 | Column 1 | score") && preOn.endsWith("Column 1 | Column 1 (other) | score"), `add-header updates preview (${preOff} -> ${preOn})`);
  const hn = await count();
  await p.getByRole("button", { name: "Join", exact: true }).click();
  await wait(1500);
  const hMade = await p.evaluate((srcId) => ({
    newHeader: window.__nde.tab.header,
    srcHeader: window.__nde.tabs.find((x) => x.id === srcId).header,
    rows: window.__nde.backend.table(window.__nde.backend.get(window.__nde.tab.id)),
  }), hLeft);
  ok(
    (await count()) === hn + 1 &&
      hMade.newHeader === true &&
      hMade.srcHeader === false &&
      JSON.stringify(hMade.rows) === JSON.stringify([["Column 1", "Column 1 (other)", "score"], ["1", "Mockburg", "10"], ["2", "", ""]]),
    `add-header creates header row and keeps source header=false (${JSON.stringify(hMade)})`,
  );

  ok(errors.length === 0, `no page errors (${errors.join("; ")})`);
  console.log(failed ? `${failed} FAILED` : "ALL PASSED");
  await b.close();
  process.exit(failed ? 1 : 0);
})();
