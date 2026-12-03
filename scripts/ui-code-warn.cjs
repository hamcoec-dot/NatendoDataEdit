// UI test: "Write the display format into the cells" asks first for a custom code that hides or replaces values,
// with Cancel as the default; other codes are written without asking.
// Run: (cd ui && npx vite --port 5409) then NODE_PATH=<folder with playwright> node scripts/ui-code-warn.cjs [url]
const { chromium } = require("playwright");
const url = process.argv[2] || "http://localhost:5409";
(async () => {
  const b = await chromium.launch({ channel: "msedge" });
  const p = await (await b.newContext({ viewport: { width: 1200, height: 800 } })).newPage();
  const errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  await p.goto(url);
  await p.waitForFunction(() => window.__nde, null, { timeout: 10000 });
  let failed = 0;
  const ok = (cond, msg) => {
    if (!cond) failed++;
    console.log(`${cond ? "PASS" : "FAIL"} ${msg}`);
  };
  await p.evaluate(() => window.__nde.addTab(window.__nde.backend.mockFileTab("amounts.csv", [["amount"], ["-5"], ["7"], ["-12"]])));
  await p.waitForTimeout(900);
  const yes = await p.$('button:has-text("Yes, column names")');
  if (yes) await yes.click();
  await p.waitForTimeout(400);
  const bake = async (code) => {
    await p.evaluate((code) => {
      const t = window.__nde.tab;
      t.columns.formats.set(0, { kind: "custom", decimals: 2, thousands: true, symbol: "$", date: "iso", time: "hm12", code });
      t.bump();
      window.__nde.grid.select({ row: 1, col: 0 }, { row: 1, col: 0 });
      window.__nde.reg.run("format.bakeDisplay");
    }, code);
    await p.waitForTimeout(600);
  };
  const dialog = async () => ((await p.textContent('[role="alertdialog"]', { timeout: 500 }).catch(() => "")) || "").replace(/\s+/g, " ");
  const modified = () => p.evaluate(() => window.__nde.tab.info.modified);

  await bake("0;0");
  const said = await dialog();
  ok(/2 cells would lose something\. For example, -5 would be written as 5\./.test(said), `asks, with a count and an example (${said})`);
  await p.keyboard.press("Enter");
  await p.waitForTimeout(400);
  ok((await dialog()) === "" && !(await modified()), "Enter is Cancel: nothing written");
  await bake("0;0");
  await p.click('button:has-text("Write anyway")');
  await p.waitForTimeout(600);
  ok(await modified(), "Write anyway writes");
  await p.keyboard.press("Control+z");
  await p.waitForTimeout(400);
  await bake("0.00;-0.00");
  ok((await dialog()) === "" && (await modified()), "a code that keeps the sign is written without asking");
  ok(errors.length === 0, `no page errors (${errors.join(" ")})`);
  console.log(failed ? `${failed} FAILED` : "ALL PASSED");
  await b.close();
  process.exit(failed ? 1 : 0);
})();
