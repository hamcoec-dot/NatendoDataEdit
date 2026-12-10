// UI test of Filter columns: the dialog counts, OK hides the columns that don't match, the status pill says how many
// are showing, and Clear brings them back.
// Run: (cd ui && npx vite --port 5197) then
// NODE_PATH=<folder with playwright> node scripts/ui-colfilter.cjs [screenshot dir] [url]
const { chromium } = require("playwright");
const path = require("path");
const out = process.argv[2];
const url = process.argv[3] || "http://localhost:5197";
(async () => {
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
  await p.goto(url);
  await p.keyboard.press("Control+n");
  await p.waitForTimeout(800);
  await p.evaluate(async () => {
    window.__nde.grid.select({ row: 0, col: 0 }, { row: 0, col: 0 });
    window.__nde.grid.focus();
    await navigator.clipboard.writeText(["name", "", "city"].join(String.fromCharCode(9)) + String.fromCharCode(10) + ["Ann", "", "Ames"].join(String.fromCharCode(9)) + String.fromCharCode(10) + ["Bo", "", "Bly"].join(String.fromCharCode(9)) + String.fromCharCode(10));
  });
  await p.keyboard.press("Control+v");
  await p.waitForTimeout(600);
  const hidden = () => p.evaluate(() => [0, 1, 2].filter((c) => window.__nde.tab.columns.isHidden(c)));
  await p.keyboard.press("Alt+q");
  await p.keyboard.type("filter columns");
  await p.waitForTimeout(300);
  await p.keyboard.press("Enter");
  const dlg = p.getByRole("dialog");
  await dlg.getByText("Leave out empty columns").click();
  await p.waitForTimeout(800);
  ok(/2 of 3 columns match/.test(await dlg.innerText()), "the dialog counts the columns that match");
  if (out) await p.screenshot({ path: path.join(out, "colfilter-dialog.png") });
  await dlg.getByRole("button", { name: "OK" }).click();
  await p.waitForTimeout(500);
  ok(JSON.stringify(await hidden()) === "[1]", `the empty column is hidden (${JSON.stringify(await hidden())})`);
  const pill = p.getByTestId("column-filter-pill");
  const words = (await pill.innerText().catch(() => "")).replace(/\s+/g, " ");
  ok(/Columns filtered: 2 of 3/.test(words), `the pill says how many show (${words})`);
  if (out) await p.screenshot({ path: path.join(out, "colfilter-pill.png") });
  await pill.getByRole("button", { name: "Clear the column filter" }).click();
  await p.waitForTimeout(400);
  ok((await hidden()).length === 0 && (await pill.count()) === 0, "Clear shows the column again and the pill goes");
  ok(errors.length === 0, `no page errors ${errors.join(" | ")}`);
  console.log(failed ? `${failed} FAILED` : "ALL PASS");
  await b.close();
  process.exit(failed ? 1 : 0);
})();
