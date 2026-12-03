// UI walk-through (browser stand-in) of date display formats in a Date (day first) column: what the grid is
// copied as, what "Write the display format into the cells" puts in the file, and its message. Made-up data.
// Run: (cd ui && npx vite --port 5321) then NODE_PATH=<folder with playwright> node scripts/ui-dayfirst.cjs [dir] [url]
const { chromium } = require("playwright");
const path = require("path");
const out = process.argv[2];
const url = process.argv[3] || "http://localhost:5321";
(async () => {
  const b = await chromium.launch({ channel: "msedge" });
  const p = await b.newPage({ viewport: { width: 1360, height: 860 } });
  const errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  await p.goto(url);
  await p.waitForFunction(() => window.__nde, null, { timeout: 10000 });
  let failed = 0;
  const ok = (cond, msg) => {
    if (!cond) failed++;
    console.log(`${cond ? "PASS" : "FAIL"} ${msg}`);
  };
  const settle = () => p.waitForTimeout(500);
  await p.evaluate(() => {
    const n = window.__nde;
    n.addTab(n.backend.mockRowsTab("born", [["born", "us"], ["03/12/2026", "03/12/2026"], ["13/12/2026", "12/13/2026"], ["12/31/2026", "31/12/2026"]]));
  });
  await settle();
  await p.evaluate(() => {
    const t = window.__nde.tab;
    t.header = true;
    t.bump();
    window.__nde.grid.select({ row: 1, col: 0 }, { row: 1, col: 0 });
    window.__nde.grid.focus();
  });
  const menu = async (top, item) => {
    await p.getByText(top, { exact: true }).first().click();
    await settle();
    await p.getByText(item, { exact: false }).first().click();
    await settle();
  };
  await menu("Format", "Treat this column as Date, day first");
  await p.evaluate(() => {
    const t = window.__nde.tab;
    for (const c of [0, 1]) t.columns.formats.set(c, { kind: "date", decimals: 2, thousands: true, symbol: "$", date: "iso", time: "hm", code: "" });
    t.bump();
    window.__nde.grid.select({ row: 1, col: 0 }, { row: 3, col: 1 });
    window.__nde.grid.focus();
  });
  await settle();
  if (out) await p.screenshot({ path: path.join(out, "dayfirst-shown.png") });
  await menu("Format", "Write the display format into the cells");
  const rows = await p.evaluate(() => {
    const n = window.__nde;
    const d = n.backend.get(n.tab.id);
    return Array.from({ length: n.backend.rowCount(d) }, (_, r) => [0, 1].map((c) => n.backend.value(d, r, c)).join(","));
  });
  ok(rows[1] === "2026-12-03,2026-03-12", `day-first column written day first, the other month first (${rows[1]})`);
  ok(rows[2] === "2026-12-13,2026-12-13", `13/12 and 12/13 (${rows[2]})`);
  ok(rows[3] === "12/31/2026,31/12/2026", `dates that read only the other way round stay as typed (${rows[3]})`);
  const status = (await p.textContent("footer.status")).replace(/\s+/g, " ");
  ok(/looks (month|day)-first \(e\.g\. /.test(status), `the message counts them with an example (${status.slice(0, 160)})`);
  if (out) await p.screenshot({ path: path.join(out, "dayfirst-written.png") });
  ok(!errors.length, `no page errors ${errors.join("; ")}`);
  await b.close();
  console.log(failed ? `${failed} FAILED` : "ALL PASS");
  process.exit(failed ? 1 : 0);
})();
