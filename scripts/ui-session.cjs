// UI test of the start-up offer (0.4.7): files open already, such as one
// double-clicked in Windows, are not offered back, and after Reopen that
// file stays in front, even when its open finishes mid-reopen. Since 0.7.1
// (Nate): when Windows started the app to open a file, nothing is asked
// ("Reopen ... from last time?" only on a plain start); with the setting to
// always reopen, last time's files still come back, that file in front.
// Run: (cd ui && npx vite --port 5208) then
// NODE_PATH=<folder with playwright> node scripts/ui-session.cjs [screenshot folder] [url]
const { chromium } = require("playwright");
const path = require("path");
const url = process.argv[3] || "http://localhost:5208";
(async () => {
  const b = await chromium.launch({ channel: "msedge" });
  const p = await (await b.newContext({ viewport: { width: 1360, height: 860 } })).newPage();
  const errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  let failed = 0;
  const ok = (cond, msg) => {
    if (!cond) failed++;
    console.log(`${cond ? "PASS" : "FAIL"} ${msg}`);
  };
  const wait = (ms) => p.waitForTimeout(ms);
  const V = "C:/Data/voters.csv";
  const P = "C:/Data/precincts.csv";
  const T = "C:/Data/towns.csv";
  const front = () => p.evaluate(() => window.__nde.tab?.info.path ?? null);
  const paths = () => p.evaluate(() => window.__nde.tabs.map((t) => t.info.path));
  const fresh = async (launched = false, setting = "ask") => {
    await p.goto(url);
    await wait(600);
    await p.evaluate(([l, s]) => {
      window.__nde.resetStart();
      window.__nde.backend.launched = l;
      window.__nde.setReopen(s);
    }, [launched, setting]);
  };
  const offer = async () => {
    await p.evaluate(() => void window.__nde.startSession());
    const box = p.locator(".dialog[role=alertdialog]");
    await box.waitFor({ timeout: 3000 }).catch(() => {});
    return box;
  };

  // 0. Started by a double-click on a file (setting: ask): no question, only that file.
  await fresh(true);
  await p.evaluate(([v, pp, t]) => {
    const be = window.__nde.backend;
    be.seedSession([v, pp, t], 1);
    be.osOpen(v);
  }, [V, P, T]);
  await wait(400);
  await p.evaluate(() => void window.__nde.startSession());
  await wait(1000);
  ok((await p.locator(".dialog[role=alertdialog]").count()) === 0, "started to open a file: no question about last time");
  ok(JSON.stringify(await paths()) === JSON.stringify([V]), "only the double-clicked file is open");
  // ...and last time's other files stay remembered (review F1): the next save keeps them, after the open tab.
  const kept = await p.evaluate(async () => {
    const n = window.__nde;
    await n.backend.sessionSave(n.tabs.map((t) => ({ doc: t.id, view: null, row: 0, col: 0, active: true })));
    return (await n.backend.sessionList()).map((i) => `${i.name}${i.active ? "*" : ""}`);
  });
  ok(JSON.stringify(kept) === JSON.stringify(["voters.csv*", "precincts.csv", "towns.csv"]), `last time's files are still remembered (${kept})`);

  // 0b. A plain start (no file): the question is asked.
  await fresh(false);
  await p.evaluate(([pp, t]) => window.__nde.backend.seedSession([pp, t], 1), [P, T]);
  let box0 = await offer();
  ok((await box0.count()) === 1 && /Reopen 2 files from last time\?/.test((await box0.textContent()) ?? ""), "a plain start asks");
  await box0.getByRole("button", { name: "Not now" }).click();
  await wait(300);

  // 1. Started by a double-click, setting "always reopen": the others come back, no question.
  await fresh(true, "always");
  await p.evaluate(([v, pp, t]) => {
    const be = window.__nde.backend;
    be.seedSession([v, pp, t], 1);
    be.osOpen(v);
  }, [V, P, T]);
  await wait(400);
  ok((await front()) === V, "the double-clicked file is open");
  await p.evaluate(() => void window.__nde.startSession());
  await wait(1500);
  ok((await p.locator(".dialog[role=alertdialog]").count()) === 0, "always reopen: nothing asked");
  let box;
  const all = await paths();
  ok(all.length === 3 && new Set(all).size === 3, `three tabs, no copy (${all.length})`);
  ok((await front()) === V, "after Reopen the double-clicked file is in front");

  // 2. A file opened from Windows (app already starting, not started for it) that finishes opening in the
  //    middle of the reopen: asked, and it stays in front.
  await fresh();
  await p.evaluate(([v, pp, t]) => window.__nde.backend.seedSession([pp, t], 0, { n: 1, path: v }), [V, P, T]);
  box = await offer();
  await box.getByRole("button", { name: "Reopen" }).click();
  await wait(1500);
  ok((await paths()).length === 3, "all three open");
  ok((await front()) === V, "a file arriving mid-reopen stays in front");

  // 3. No file from Windows: last time's front tab is in front.
  await fresh();
  await p.evaluate(([pp, t]) => window.__nde.backend.seedSession([pp, t], 1), [P, T]);
  box = await offer();
  await box.getByRole("button", { name: "Reopen" }).click();
  await wait(1500);
  ok((await front()) === T, "without one, last time's front tab is in front");

  // 4. The only remembered file is the one open: nothing is asked.
  await fresh();
  await p.evaluate((v) => {
    const be = window.__nde.backend;
    be.seedSession([v], 0);
    be.osOpen(v);
  }, V);
  await wait(400);
  await p.evaluate(() => void window.__nde.startSession());
  await wait(800);
  ok((await p.locator(".dialog[role=alertdialog]").count()) === 0, "nothing to offer: no question");

  if (process.argv[2]) await p.screenshot({ path: path.join(process.argv[2], "session.png") });
  ok(errors.length === 0, `no page errors ${errors.join(" | ")}`);
  console.log(failed ? `${failed} FAILED` : "ALL PASS");
  await b.close();
  process.exit(failed ? 1 : 0);
})();
