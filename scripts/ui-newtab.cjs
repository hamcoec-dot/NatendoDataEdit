// UI test of "Put the result in a new tab": a join with columns picked from each file, then Remove duplicates,
// Split into rows, Choose and order columns and Append. The tab started from never changes. Made-up data.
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

  ok(errors.length === 0, `no page errors (${errors.join("; ")})`);
  console.log(failed ? `${failed} FAILED` : "ALL PASSED");
  await b.close();
  process.exit(failed ? 1 : 0);
})();
