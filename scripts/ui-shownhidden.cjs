// UI test of "shown cells only" and "hidden cells only": the row filter, Filter columns and hand-hiding, from the
// tab menu, the selection, Copy selection to another file, the clipboard, and "Which cells" in the dialogs. The tab copied from never changes.
// Made-up data.
// Run: (cd ui && npx vite --port 5208 --strictPort) then
// NODE_PATH=<folder with playwright> node scripts/ui-shownhidden.cjs [screenshot dir] [url]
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
  const said = async (re) => re.test(await p.locator("body").innerText());
  const run = async (id) => {
    await p.evaluate((c) => window.__nde.reg.run(c), id);
    await wait(800);
  };
  const select = async (a, f) => {
    await p.evaluate(([x, y]) => window.__nde.grid.select({ row: x[0], col: x[1] }, { row: y[0], col: y[1] }), [a, f]);
    await wait(200);
  };

  await p.goto(url);
  await p.keyboard.press("Control+n");
  await wait(800);
  const rows = [
    ["id", "name", "city", "score"],
    ["1", "Ann Example", "Testville", "5"],
    ["2", "Bo Sample", "Sampleton", "70"],
    ["3", "Cy Placeholder", "Testville", "9"],
    ["4", "Di Mockup", "Mockburg", "31"],
    ["5", "Ed Fixture", "Testville", "12"],
  ];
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
  // Work on a copy: the stand-in never filters out rows that were typed or pasted in.
  await run("file.duplicate");
  const src = await p.evaluate(() => window.__nde.tab.id);
  const state = () =>
    p.evaluate((k) => {
      const t = window.__nde.tabs.find((x) => x.id === k);
      const d = window.__nde.backend.get(k);
      return JSON.stringify([window.__nde.backend.table(d), d.undo.length, t.info.modified, t.info.rows, t.columns.hiddenList()]);
    }, src);
  const home = async () => {
    await p.evaluate((k) => window.__nde.activate(window.__nde.tabs.findIndex((x) => x.id === k)), src);
    await wait();
  };
  const here = () =>
    p.evaluate(() => {
      const t = window.__nde.tab;
      const m = window.__nde.backend;
      return { name: t.info.name, cells: m.table(m.get(t.id)).map((r) => r.join("|")), hidden: t.columns.hiddenList().length, filtered: !!t.info.filtered };
    });
  const closeCopy = async () => {
    await p.evaluate(async () => {
      const m = window.__nde.backend;
      const t = window.__nde.tab;
      m.get(t.id).clean = m.get(t.id).undo.length;
      t.info.modified = false;
    });
    await run("file.close");
    await home();
  };
  const same = (a, c) => JSON.stringify(a) === JSON.stringify(c);
  /** Run a command from the source tab, check the new tab, close it; the source is as it was. */
  const copy = async (id, want, words, msg, shotName) => {
    await home();
    const was = await state();
    const n = await p.evaluate(() => window.__nde.tabs.length);
    await run(id);
    const got = await here();
    ok((await p.evaluate(() => window.__nde.tabs.length)) === n + 1 && same(got.cells, want), `${msg}: ${JSON.stringify(got.cells)}`);
    ok(got.hidden === 0 && !got.filtered, `${msg}: nothing hidden in the copy`);
    ok(await said(words), `${msg}: the status says ${words}`);
    if (shotName) await shot(shotName);
    await closeCopy();
    ok((await state()) === was, `${msg}: the tab copied from is unchanged`);
    return got;
  };
  const clip = async (want, words, msg) => {
    await home();
    const was = await state();
    await run("edit.copyHidden");
    const text = await p.evaluate(() => navigator.clipboard.readText());
    const got = text.split(/\r?\n/).filter(Boolean).map((l) => l.split(TAB).join("|"));
    ok(same(got, want), `${msg}: ${JSON.stringify(got)}`);
    ok(await said(words), `${msg}: the status says ${words}`);
    ok((await state()) === was, `${msg}: the tab is unchanged`);
  };
  const all = rows.map((r) => r.join("|"));
  const pick = (ids, cols) => [rows[0], ...ids.map((i) => rows[i])].map((r) => cols.map((c) => r[c]).join("|"));

  // Nothing hidden: what is shown, said plainly.
  const first = await copy("file.duplicateHidden", all, /Nothing is hidden, so this is what is shown/, "nothing hidden");
  ok(/ \(hidden\)$/.test(first.name), `named (hidden): ${first.name}`);
  await clip(all, /Nothing is hidden/, "nothing hidden, clipboard");

  // The column filter alone (the corner button).
  await home();
  await p.getByRole("button", { name: "Filter columns", exact: true }).click();
  const menu = p.getByRole("dialog", { name: "Filter columns" });
  await menu.waitFor();
  await wait();
  await menu.locator("label.row", { has: p.locator("span.v", { hasText: "score" }) }).locator("input").click();
  await menu.getByRole("button", { name: "OK", exact: true }).click();
  await wait();
  ok((await p.getByTestId("column-filter-pill").count()) === 1, "the column filter is on");
  await copy("file.duplicateHidden", pick([1, 2, 3, 4, 5], [3]), /The hidden columns:/, "column filter only");
  const shown = await copy("file.duplicateShown", pick([1, 2, 3, 4, 5], [0, 1, 2]), /Shown cells only/, "shown, column filter");
  ok(/ \(shown\)$/.test(shown.name), `named (shown): ${shown.name}`);

  // And a column hidden by hand.
  await home();
  await select([1, 1], [1, 1]);
  await run("format.hideCols");
  await copy("file.duplicateHidden", pick([1, 2, 3, 4, 5], [1, 3]), /The hidden columns:/, "column filter and hand-hidden column");

  // Now the row filter too (the column's filter menu): where hidden rows and columns cross.
  await home();
  await select([1, 2], [1, 2]);
  await run("data.filterMenu");
  const rowMenu = p.getByRole("dialog", { name: "Filter city" });
  await rowMenu.waitFor();
  await wait();
  await rowMenu.locator("label", { hasText: "Sampleton" }).locator("input").click();
  await rowMenu.getByRole("button", { name: "OK", exact: true }).click();
  await wait(800);
  ok((await p.evaluate(() => window.__nde.tab.info.rows)) === 5, "the row filter is on");
  await copy("file.duplicateHidden", pick([2], [1, 3]), /The hidden columns of the hidden rows/, "row filter and columns", "cross");

  // And a row hidden by hand (shown row 3 is id 4).
  await home();
  await select([3, 0], [3, 0]);
  await run("format.hideRows");
  ok((await p.evaluate(() => window.__nde.tab.info.rows)) === 4, "a row is hidden by hand");
  await copy("file.duplicateHidden", pick([2, 4], [1, 3]), /The hidden columns of the hidden rows/, "all four kinds");
  await copy("file.duplicateShown", pick([1, 3, 5], [0, 2]), /Shown cells only/, "shown, all four kinds");
  await clip(pick([2, 4], [1, 3]), /The hidden columns of the hidden rows/, "all four kinds, clipboard");

  // The selection: from the first shown data row to the third, over id..score.
  await home();
  await select([1, 0], [3, 3]);
  await copy("tools.selectionTabHidden", pick([2, 4], [1, 3]), /from the selection/, "hidden cells in the selection");
  await home();
  await select([1, 0], [2, 2]);
  await copy("tools.selectionTabHidden", pick([2], [1]), /The hidden columns of the hidden rows/, "a smaller selection");

  // The tab right-click menu.
  await home();
  const at = await p.evaluate((k) => window.__nde.tabs.findIndex((x) => x.id === k), src);
  await p.locator(`[data-tab-index="${at}"]`).click({ button: "right" });
  await wait();
  ok((await said(/shown cells only/)) && (await said(/hidden cells only/)), "both are on the tab's right-click menu");
  await shot("tab-menu");
  await p.keyboard.press("Escape");
  await wait();

  // Rows only: show the columns again.
  await home();
  await run("format.showAllCols");
  ok((await p.evaluate(() => window.__nde.tab.columns.hiddenList().length)) === 0, "columns shown again");
  await copy("file.duplicateHidden", pick([2, 4], [0, 1, 2, 3]), /The hidden rows:/, "row filter and hand-hidden row only", "rows-only");
  await clip(pick([2, 4], [0, 1, 2, 3]), /The hidden rows:/, "rows only, clipboard");

  // Copy selection to another file › New file from the hidden cells.
  await home();
  await select([1, 0], [3, 1]);
  const was = await state();
  await p.evaluate(() => void window.__nde.reg.run("edit.copyToTab"));
  await wait();
  await shot("copy-selection-dialog");
  await p.getByRole("button", { name: "New file from the hidden cells" }).click();
  await wait(900);
  const made = await here();
  ok(same(made.cells, pick([2, 4], [0, 1])), `New file from the hidden cells: ${JSON.stringify(made.cells)}`);
  await closeCopy();
  ok((await state()) === was, "the tab is unchanged");

  // "Which cells" in Export, Split, the database, encrypted and share-safe copies: rows are still hidden; hide
  // two columns again.
  await home();
  await select([1, 1], [1, 1]);
  await run("format.hideCols");
  await select([1, 3], [1, 3]);
  await run("format.hideCols");
  const kept = await state();
  const which = () => p.getByTestId("which-cells");
  const given = () => p.evaluate(() => JSON.stringify(window.__nde.backend.lastCells));
  const want = (command, cells) => JSON.stringify({ command, cells });
  const shownPart = { title: "", hidden_rows: false, cols: [0, 2] };
  const hiddenPart = { title: "", hidden_rows: true, cols: [1, 3] };
  const press = async (name) => {
    await p.getByRole("button", { name, exact: true }).click();
    await wait(800);
  };
  const open = async (id) => {
    await home();
    await run(id);
    await which().waitFor();
    ok((await which().inputValue()) === "default", `${id}: Shown rows, all columns is the default`);
  };
  const choose = async (v) => {
    await which().selectOption(v);
    await wait(600);
  };

  // Export: preview, clipboard and file.
  await open("file.export");
  await p.locator("select", { has: p.locator('option[value="json_lines"]') }).selectOption("json_lines");
  await p.getByLabel(/Rows as lists/).check();
  const preview = async () => (await p.locator("pre.preview").innerText()).trim().split(/\r?\n/);
  await wait(600);
  ok((await preview()).length === 3, "default preview: the three shown rows");
  await choose("hidden");
  ok(await said(/The hidden columns of the hidden rows\./), "Export says what Hidden takes");
  ok(same(await preview(), ['["Bo Sample","70"]', '["Di Mockup","31"]']), `hidden preview: ${JSON.stringify(await preview())}`);
  await shot("export-which");
  await press("Copy to clipboard");
  const text = (await p.evaluate(() => navigator.clipboard.readText())).trim().split(/\r?\n/);
  ok(same(text, ['["Bo Sample","70"]', '["Di Mockup","31"]']), `hidden export on the clipboard: ${JSON.stringify(text)}`);
  ok((await given()) === want("exportText", hiddenPart), `exportText was given ${await given()}`);
  await open("file.export");
  await choose("shown");
  await press("Export to file…");
  ok((await given()) === want("exportFile", shownPart), `exportFile was given ${await given()}`);
  await open("file.export");
  await press("Export to file…");
  ok((await given()) === want("exportFile", null), `the default export is the plain one: ${await given()}`);

  await open("tools.split");
  await choose("hidden");
  await shot("split-which");
  await press("Choose…");
  ok((await given()) === want("splitToFiles", hiddenPart), `split was given ${await given()}`);

  await open("file.saveSqlite");
  await choose("shown");
  await press("Save…");
  ok((await given()) === want("sqliteSave", shownPart), `database was given ${await given()}`);

  await open("file.saveEncrypted");
  await choose("hidden");
  await p.getByLabel("Password", { exact: true }).fill("a long made-up password");
  await p.getByLabel("Type it again").fill("a long made-up password");
  await shot("encrypted-which");
  await press("Save…");
  ok((await given()) === want("saveEncrypted", hiddenPart), `encrypted copy was given ${await given()}`);

  await open("file.safeCopy");
  await wait(600);
  await choose("hidden");
  await shot("safe-which");
  await press("Save a share-safe copy…");
  ok((await given()) === want("saveSafeCopy", hiddenPart), `share-safe copy was given ${await given()}`);
  ok((await state()) === kept, "the tab is unchanged by all of these");

  ok(errors.length === 0, `no page errors ${errors.join("; ")}`);
  await b.close();
  console.log(failed ? `${failed} failed` : "all passed");
  process.exit(failed ? 1 : 0);
})();
