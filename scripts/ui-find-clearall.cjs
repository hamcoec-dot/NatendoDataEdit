// UI test: closing the Find bar clears the find highlights on EVERY tab (X, then Esc).
// Run: (cd ui && npx vite --port 5197) then
// NODE_PATH=<folder with playwright> node scripts/ui-find-clearall.cjs [screenshot dir] [url]
const { chromium } = require("playwright");
const url = process.argv[3] || "http://localhost:5197";
(async () => {
  const b = await chromium.launch(process.env.NDE_BROWSER === "chromium" ? { executablePath: process.env.NDE_CHROMIUM } : { channel: "msedge" });
  const p = await b.newPage({ viewport: { width: 1360, height: 860 } });
  const errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  let failed = 0;
  const ok = (c, m) => { if (!c) failed++; console.log(`${c ? "PASS" : "FAIL"} ${m}`); };
  await p.goto(url);
  await p.keyboard.press("Control+o");
  await p.waitForTimeout(3500);
  await p.keyboard.press("Control+o");
  await p.waitForTimeout(3500);
  const n = await p.evaluate(() => window.__nde.tabs.length);
  ok(n >= 2, `two tabs open (${n})`);
  const state = () => p.evaluate(() => window.__nde.tabs.map((t) => [!!t.findSpec, t.findHits.size]));
  const tabBtn = (i) => p.locator(".tabs [role=tab], .tab").nth(i);
  for (const how of ["x", "esc"]) {
    for (let i = 0; i < 2; i++) {
      await p.evaluate((i) => window.__nde.tabs[i] && window.__nde.grid.focus(), i);
      await p.evaluate((i) => { const t = window.__nde.tabs[i]; document.querySelectorAll(".tab, [role=tab]")[i]?.click(); }, i);
      await p.waitForTimeout(600);
      await p.evaluate(() => window.__nde.grid.focus());
      if (!(await p.isVisible(".find"))) await p.keyboard.press("Control+f");
      await p.fill("input[aria-label='Find']", "Lisbon");
      await p.waitForTimeout(1000);
    }
    const before = await state();
    ok(before.slice(0, 2).every((s) => s[0]), `${how}: both tabs have a find on (${JSON.stringify(before)})`);
    if (how === "x") await p.click(".find button[aria-label='Close find']");
    else await p.keyboard.press("Escape");
    await p.waitForTimeout(500);
    const after = await state();
    ok(after.every((s) => !s[0] && s[1] === 0), `${how}: every tab's highlights are cleared (${JSON.stringify(after)})`);
  }
  ok(errors.length === 0, `no page errors ${errors.join(" | ")}`);
  console.log(failed ? `${failed} FAILED` : "ALL PASS");
  await b.close();
  process.exit(failed ? 1 : 0);
})();
