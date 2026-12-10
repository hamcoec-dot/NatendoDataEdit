// UI test of Filter columns: the corner's button opens a dropdown like the row filter's. Ticks, search, columns
// hidden by hand, Clear, the status pill, the Condition tab, the keyboard, and 16,384 columns. Made-up data.
// Run: (cd ui && npx vite --port 5197) then
// NODE_PATH=<folder with playwright> node scripts/ui-colfilter.cjs [screenshot dir] [url]
const { chromium } = require("playwright");
const fs = require("fs");
const path = require("path");
const out = process.argv[2];
const url = process.argv[3] || "http://localhost:5197";
const TAB = String.fromCharCode(9);
const NL = String.fromCharCode(10);
(async () => {
  if (out) fs.mkdirSync(out, { recursive: true });
  const b = await chromium.launch({ channel: "msedge" });
  const ctx = await b.newContext({ viewport: { width: 1360, height: 860 }, permissions: ["clipboard-read", "clipboard-write"] });
  const p = await ctx.newPage();
  const errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  let failed = 0;
  const ok = (cond, msg) => {
    if (!cond) failed++;
    console.log(`${cond ? "PASS" : "FAIL"} ${msg}`);
  };
  const wait = (ms = 400) => p.waitForTimeout(ms);
  const paste = async (text) => {
    await p.keyboard.press("Control+n");
    await wait(800);
    await p.evaluate(async (t) => {
      window.__nde.grid.select({ row: 0, col: 0 }, { row: 0, col: 0 });
      window.__nde.grid.focus();
      await navigator.clipboard.writeText(t);
    }, text);
    await p.keyboard.press("Control+v");
    await wait(900);
    // The first row holds the titles.
    await p.evaluate(() => {
      window.__nde.tab.header = true;
      window.__nde.tab.bump();
    });
    await wait();
  };
  const rows = [
    ["name", "empty", "city", "state", "city", "score"],
    ["Ann Example", "", "Testville", "ZZ", "Mockburg", "5"],
    ["Bo Sample", "", "Sampleton", "ZZ", "Mockburg", "70"],
    ["Cy Placeholder", "", "Testville", "ZZ", "Fakeford", ""],
  ];
  await p.goto(url);
  await paste(rows.map((r) => r.join(TAB)).join(NL) + NL);
  const hidden = () => p.evaluate(() => [0, 1, 2, 3, 4, 5].filter((c) => window.__nde.tab.columns.isHidden(c)));
  const is = async (want, msg) => {
    const got = JSON.stringify(await hidden());
    ok(got === JSON.stringify(want), `${msg} (hidden ${got})`);
  };
  const corner = p.getByRole("button", { name: "Filter columns", exact: true });
  const menu = p.getByRole("dialog", { name: "Filter columns" });
  const box = (name) => menu.locator("label.row", { has: p.locator("span.v", { hasText: name }) }).locator("input");
  const pill = p.getByTestId("column-filter-pill");
  const words = async () => (await pill.innerText().catch(() => "")).replace(/\s+/g, " ");
  const press = (name) => menu.getByRole("button", { name, exact: true }).click();
  const open = async () => {
    await corner.click();
    await menu.waitFor();
    await wait();
  };

  // The list, its names and counts.
  await open();
  const names = await menu.locator("label.row span.v").allInnerTexts();
  ok(JSON.stringify(names.slice(0, 6)) === JSON.stringify(["name", "empty", "city (C)", "state", "city (E)", "score"]), `the list names the columns, doubles with letters (${names.slice(0, 6)})`);
  const counts = await menu.locator("label.row span.n").allInnerTexts();
  ok(JSON.stringify(counts.slice(0, 6)) === JSON.stringify(["3", "0", "3", "3", "3", "2"]), `counts on the right (${counts.slice(0, 6)})`);
  ok((await menu.locator("input.search").evaluate((e) => e === document.activeElement)) === true, "the search box has the keyboard");
  if (out) await p.screenshot({ path: path.join(out, "colfilter-menu.png") });

  // Untick two, OK, with the cursor on one of them.
  await p.evaluate(() => window.__nde.grid.select({ row: 1, col: 1 }, { row: 1, col: 1 }));
  await open();
  await box("empty").click();
  await box("state").click();
  await press("OK");
  await wait();
  await is([1, 3], "OK hides the two unticked columns");
  const cur = await p.evaluate(() => window.__nde.tab.cell.col);
  ok(cur === 0 || cur === 2, `the cursor moved to the nearest shown column (${cur})`);
  ok(/Columns filtered: 4 of 6/.test(await words()), `the pill says how many show (${await words()})`);
  ok((await pill.getByRole("button", { name: "Run the column filter again" }).count()) === 0, "no Run again for a ticks filter");
  if (out) await p.screenshot({ path: path.join(out, "colfilter-pill.png") });

  // The pill reopens the menu with the ticks as left.
  await pill.getByRole("button", { name: "Change the column filter" }).click();
  await menu.waitFor();
  await wait();
  ok(!(await box("empty").isChecked()) && !(await box("state").isChecked()) && (await box("name").isChecked()), "reopened, the ticks are as left");
  await press("Clear column filter");
  await wait();
  await is([], "Clear column filter shows them again");
  ok((await pill.count()) === 0, "and the pill goes");

  // A column hidden by hand stays so.
  await p.evaluate(() => {
    window.__nde.tab.columns.setWidth(5, 0);
    window.__nde.tab.bump();
  });
  await open();
  const scoreRow = (await menu.locator("label.row", { has: p.locator("span.v", { hasText: "score" }) }).innerText()).replace(/\s+/g, " ");
  ok(/hidden/.test(scoreRow) && !(await box("score").isChecked()), `a hand-hidden column is unticked and says so (${scoreRow})`);
  await box("empty").click();
  await press("OK");
  await wait();
  await is([1, 5], "left unticked it stays hidden");
  ok(/Columns filtered: 5 of 6/.test(await words()), `and is not counted as filtered (${await words()})`);
  await pill.getByRole("button", { name: "Clear the column filter" }).click();
  await wait();
  await is([5], "Clear leaves the hand-hidden column hidden");
  await open();
  await box("score").click();
  await press("OK");
  await wait();
  await is([], "ticking it shows it");

  // Search, then OK keeps only the ticked matches. Enter is OK.
  await open();
  await menu.getByLabel("Search columns").fill("city");
  await p.keyboard.press("Enter");
  await wait();
  await is([0, 1, 3, 5], "with a search, OK keeps only the ticked matches");

  // Select all with no search, nothing ticked, the quick picks, Escape and click-away.
  await open();
  await menu.getByText("(Select all)").click();
  await menu.getByText("(Select all)").click();
  await press("OK");
  ok(/Tick at least one column\./.test(await menu.innerText()), "nothing ticked is refused");
  await menu.getByText("(Select all)").click();
  await press("Untick empty");
  await press("Untick one-value columns");
  ok((await box("name").isChecked()) && !(await box("empty").isChecked()) && !(await box("state").isChecked()), "the quick picks untick empty and one-value columns");
  await p.keyboard.press("Escape");
  await wait();
  ok((await menu.count()) === 0, "Escape closes");
  await is([0, 1, 3, 5], "and changes nothing");
  await open();
  await p.mouse.click(900, 600);
  await wait();
  ok((await menu.count()) === 0, "a click elsewhere closes");

  // A condition on the names.
  await open();
  await menu.getByRole("tab", { name: "Condition" }).click();
  await menu.getByLabel("Value", { exact: true }).fill("name");
  if (out) await p.screenshot({ path: path.join(out, "colfilter-condition.png") });
  await press("OK");
  await wait(900);
  await is([1, 2, 3, 4, 5], "a name condition shows the matching column only");
  ok((await pill.getByRole("button", { name: "Run the column filter again" }).count()) === 1, "a condition filter offers Run again");
  await open();
  ok((await menu.getByRole("tab", { name: "Condition" }).getAttribute("aria-selected")) === "true", "reopened on the Condition tab");
  await press("Clear column filter");
  await wait();

  // The keyboard reaches the corner button; the rest of the corner still selects all.
  await corner.focus();
  await p.keyboard.press("Enter");
  await wait();
  ok((await menu.count()) === 1, "Enter on the corner button opens the menu");
  await p.keyboard.press("Escape");
  await wait();
  const canvas = await p.locator(".grid canvas").first().boundingBox();
  await p.mouse.click(canvas.x + 32, canvas.y + 8);
  await wait();
  const sel = await p.evaluate(() => window.__nde.tab.areas.map((r) => [r.col, r.cols])[0]);
  ok(sel[0] === 0 && sel[1] >= 6 && (await menu.count()) === 0, `a click beside the button selects everything (${sel})`);

  // The command search opens the same menu.
  await p.keyboard.press("Alt+q");
  await p.keyboard.type("filter columns");
  await wait();
  await p.keyboard.press("Enter");
  await wait();
  ok((await menu.count()) === 1, "command search opens the menu");
  await p.keyboard.press("Escape");

  // The row filter menu, for comparison.
  await p.evaluate(() => window.__nde.grid.select({ row: 1, col: 0 }, { row: 1, col: 0 }));
  await p.keyboard.press("Alt+q");
  await p.keyboard.type("filter menu for this column");
  await wait();
  await p.keyboard.press("Enter");
  await wait(700);
  ok((await p.getByRole("dialog", { name: "Filter name" }).count()) === 1, "the row filter menu still opens");
  if (out) await p.screenshot({ path: path.join(out, "rowfilter-menu.png") });
  await p.keyboard.press("Escape");

  // Delete hidden columns takes those the dropdown hid and those hidden by hand, and only those.
  await open();
  await menu.getByRole("tab", { name: "Columns" }).click();
  await menu.getByText("(Select all)").click();
  if (!(await box("name").isChecked())) await menu.getByText("(Select all)").click();
  await box("empty").click();
  await box("state").click();
  await press("OK");
  await wait();
  await p.evaluate(() => {
    window.__nde.tab.columns.setWidth(5, 0);
    window.__nde.tab.bump();
  });
  await is([1, 3, 5], "two columns filtered and one hidden by hand");
  await p.keyboard.press("Alt+q");
  await p.keyboard.type("delete hidden columns");
  await wait();
  await p.keyboard.press("Enter");
  await wait();
  const asked = (await p.locator("body").innerText()).replace(/\s+/g, " ");
  ok(/3 hidden columns \(2 the column filter hides and 1 you hid\) will be deleted/.test(asked), "the question counts both kinds");
  await p.getByRole("button", { name: "Delete them" }).click();
  await wait(900);
  const left = await p.evaluate(() => [window.__nde.tab.info.cols, [0, 1, 2].map((c) => window.__nde.tab.cache.get(0, c))]);
  ok(JSON.stringify(left) === JSON.stringify([3, ["name", "city", "city"]]), `exactly those columns are gone (${JSON.stringify(left)})`);
  ok((await pill.count()) === 0 && (await hidden()).length === 0, "and the pill is gone");

  // 16,384 columns: open and search times.
  const wide = Array.from({ length: 16384 }, (_, c) => `field ${c}`).join(TAB) + NL + Array.from({ length: 16384 }, () => "v").join(TAB) + NL;
  await paste(wide);
  await wait(1500);
  const time = (what) =>
    p.evaluate(async (what) => {
      const t = performance.now();
      const dlg = () => document.querySelector('[role="dialog"][aria-label="Filter columns"]');
      const until = (f) => new Promise((r) => (function look() { if (f()) requestAnimationFrame(() => setTimeout(() => r(performance.now() - t))); else setTimeout(look, 1); })());
      if (what === "open") {
        document.querySelector('button[aria-label="Filter columns"]').click();
        return until(() => dlg() && dlg().querySelectorAll("label.row").length > 100);
      }
      const input = dlg().querySelector("input.search");
      input.value = "field 163";
      input.dispatchEvent(new Event("input", { bubbles: true }));
      return until(() => dlg().querySelectorAll("label.row").length < 200);
    }, what);
  const opened = await time("open");
  ok(opened < 1000, `16,384 columns: the list is up in ${opened.toFixed(0)} ms`);
  ok(/14,384 more; search to narrow the list\./.test(await menu.innerText()), "the rest are said to be there");
  const searched = await time("search");
  ok(searched < 1000, `16,384 columns: a search answers in ${searched.toFixed(0)} ms`);

  ok(errors.length === 0, `no page errors ${errors.join(" | ")}`);
  console.log(failed ? `${failed} FAILED` : "ALL PASS");
  await b.close();
  process.exit(failed ? 1 : 0);
})();
