// UI test of the Recovery files window (File > Recovery files): it opens at once and fills in; search, sort,
// totals, a copy in use cannot be ticked or deleted, Delete asks first (count + size, permanent), Delete older
// than, right-click row menu (Open, Compare, Delete), private leftovers (delete only, hidden from search),
// Compare, Open the folder warns first, the start-up dialog's Manage button. Made-up names only.
// Run: (cd ui && npx vite --port 5208 --strictPort) then
// NODE_PATH=<folder with playwright> node scripts/ui-recovery.cjs [screenshot dir] [url]
const { chromium } = require("playwright");
const fs = require("fs");
const path = require("path");
const out = process.argv[2];
const url = process.argv[3] || "http://localhost:5208";
(async () => {
  if (out) fs.mkdirSync(out, { recursive: true });
  const b = await chromium.launch({ channel: "msedge" });
  const ctx = await b.newContext({ viewport: { width: 1360, height: 900 } });
  const p = await ctx.newPage();
  const errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  let failed = 0;
  const ok = (cond, msg) => {
    if (!cond) failed++;
    console.log(`${cond ? "PASS" : "FAIL"} ${msg}`);
  };
  const wait = (ms = 300) => p.waitForTimeout(ms);
  const shot = async (name) => out && p.screenshot({ path: path.join(out, `${name}.png`) });
  const now = Math.floor(Date.now() / 1000);
  const day = 86400;
  const MB = 1 << 20;
  const row = (id, kind, name, folder, ageDays, bytes, extra = {}) => ({ id, kind, name, folder, saved: now - ageDays * day, rows: kind === "unsaved" ? 1000 + id : null, bytes, in_use: false, private: false, damaged: false, can_compare: true, ...extra });
  const seed = () =>
    p.evaluate(
      ([rows]) => {
        window.__nde.backend.managed = rows;
        window.__nde.backend.calls.length = 0;
      },
      [
        [
          row(1, "unsaved", "roster-sample.csv", "…\\Sample\\Lists", 1, 3 * MB),
          row(2, "unsaved", "budget-demo.csv", "…\\Demo\\Money", 40, 12 * MB),
          row(3, "unsaved", "open-now.csv", "…\\Sample\\Lists", 0, 1 * MB, { in_use: true }),
          row(4, "unsaved", "Private file", "", 5, 2 * MB, { private: true, can_compare: false, rows: null }),
          row(5, "unsaved", "gone-original.csv", "…\\Demo\\Money", 3, 1 * MB, { can_compare: false }),
          row(6, "earlier", "roster-sample.csv", "…\\Sample\\Lists", 10, 4 * MB),
          row(7, "earlier", "budget-demo.csv", "…\\Demo\\Money", 60, 5 * MB),
        ],
      ],
    );
  const calls = () => p.evaluate(() => window.__nde.backend.calls.slice());
  const body = () => p.locator("body").innerText();
  const rowOf = (name) => p.locator(".rec-list li", { hasText: name });

  await p.goto(url);
  await wait(800);

  // ---- opens at once, fills in later ----
  await p.evaluate(() => {
    window.__nde.backend.managedDelay = 900;
  });
  await seed();
  await p.evaluate(() => window.__nde.reg.run("file.recoveryFiles"));
  await wait(150);
  ok(await p.getByRole("heading", { name: "Recovery files" }).isVisible().catch(() => false) || /Recovery files/.test(await body()), "the window is open before the list arrives");
  ok(/Looking/.test(await body()), "it says it is looking while the list loads");
  await wait(1200);
  await p.evaluate(() => {
    window.__nde.backend.managedDelay = 0;
  });
  ok((await p.locator(".rec-list li").count()) === 7, "all 7 rows arrive");
  ok(/Unsaved work/.test(await body()) && /Earlier saves/.test(await body()), "two lists");
  ok(/Together 28\.0 MB on disk; 80\.0 GB free/.test(await body()), "total on disk and free space shown");
  await shot("01-window");

  // ---- search and sort ----
  await p.getByLabel("Search recovery files").fill("budget");
  await wait();
  ok((await p.locator(".rec-list li").count()) === 2, "search by name finds both budget files");
  await p.getByLabel("Search recovery files").fill("lists");
  await wait();
  ok((await p.locator(".rec-list li").count()) === 3, "search by folder works");
  await p.getByLabel("Search recovery files").fill("private");
  await wait();
  ok((await p.locator(".rec-list li").count()) === 1, "a private leftover is found only by its label");
  await p.getByLabel("Search recovery files").fill("roster OR budget");
  await wait();
  ok((await p.locator(".rec-list li").count()) === 4 && !/Private file/.test(await p.locator(".rec-list").first().innerText()), "a name search never lists private leftovers");
  // ---- power search: OR, NOT, wildcard, fields, a bad query, help ----
  const box = p.getByLabel("Search recovery files");
  const listsBefore = (await calls()).filter((c) => c === "recoveryManageList").length;
  const rowsNow = () => p.locator(".rec-list li").count();
  const hint = async () => ((await p.locator(".qhint").count()) ? (await p.locator(".qhint").innerText()).trim() : "");
  await box.fill("budget OR roster");
  await wait();
  ok((await rowsNow()) === 4 && (await hint()) === "", "OR finds both kinds of file");
  await box.fill("lists NOT roster");
  await wait();
  ok((await rowsNow()) === 1 && /open-now/.test(await p.locator(".rec-list").first().innerText()), "NOT leaves out the roster files");
  await box.fill("*-demo.cs?");
  await wait();
  ok((await rowsNow()) === 2, "a wildcard finds budget-demo.csv twice (a copy and an earlier save)");
  await box.fill("size:>4mb");
  await wait();
  ok((await rowsNow()) === 2, "size:>4mb finds the 12 MB and the 5 MB rows (4 MB is not more than 4 MB)");
  await box.fill("saved:>30d ext:csv");
  await wait();
  ok((await rowsNow()) === 4, `saved:>30d AND ext:csv finds the 4 csv rows kept in the last 30 days (${await rowsNow()})`);
  await box.fill("saved:<30d");
  await wait();
  ok((await rowsNow()) === 2, `saved:<30d finds the 2 rows kept longer ago (${await rowsNow()})`);
  await box.fill("(budget OR");
  await wait();
  ok((await hint()) === "Missing a term at the end, searching as plain words" && /Nothing here matches/.test(await body()), `a bad query gives the hint (${await hint()})`);
  await p.getByRole("button", { name: "Search help" }).click();
  const tip = await p.locator("[role=note][aria-label='Search examples']").innerText();
  ok(/roster OR ballots/.test(tip) && /size:>10mb/.test(tip) && /ext:csv,tsv/.test(tip), "the ? help lists examples (with size: here)");
  await shot("05-search-help");
  await p.getByRole("button", { name: "Search help" }).click();
  ok((await calls()).filter((c) => c === "recoveryManageList").length === listsBefore && (await calls()).some((c) => c.startsWith("recoveryManageSearch:")), "searching asks the backend about the last listing and never re-reads the disk");
  await p.getByLabel("Search recovery files").fill("");
  await p.getByLabel("Sort by").selectOption("largest");
  await wait();
  const first = await p.locator(".rec-list").first().locator("li .name").first().innerText();
  ok(first === "budget-demo.csv", `largest first: ${first}`);
  await p.getByLabel("Sort by").selectOption("az");
  await wait();
  ok((await p.locator(".rec-list").first().locator("li .name").first().innerText()) === "budget-demo.csv", "name A to Z");
  await p.getByLabel("Sort by").selectOption("newest");

  // ---- a copy in use ----
  ok(await rowOf("open-now.csv").locator("input[type=checkbox]").isDisabled(), "a copy in use cannot be ticked");
  ok(/in use/.test(await rowOf("open-now.csv").innerText()), "and is marked in use");
  ok(/private file/.test(await rowOf("Private file").innerText()), "private leftovers are marked");

  // ---- delete asks first: count and size, permanent ----
  await rowOf("budget-demo.csv").first().locator("input").check();
  await rowOf("Private file").locator("input").check();
  await wait();
  ok(/2 files ticked \(14\.0 MB\)/.test(await body()), "the ticked count and size show");
  await p.getByRole("button", { name: "Delete ticked…" }).click();
  await wait();
  let dlg = await p.getByRole("alertdialog").innerText();
  ok(/2 files, 14\.0 MB/.test(dlg) && /do not go to the Recycle Bin/.test(dlg) && /for good/.test(dlg), "the confirm says how many, how much and that it is permanent");
  await shot("02-confirm-delete");
  await p.getByRole("button", { name: "Cancel" }).last().click();
  await wait();
  ok(!(await calls()).some((c) => c.startsWith("recoveryManageDelete")), "Cancel deletes nothing");
  await p.getByRole("button", { name: "Delete ticked…" }).click();
  await wait();
  await p.evaluate(() => window.__nde.backend.calls.splice(0));
  await p.getByRole("button", { name: /^Delete 2 files for good/ }).click();
  await wait(500);
  ok((await p.locator(".rec-list li").count()) === 5, "the two rows are gone");
  ok(/Together 14\.0 MB on disk/.test(await body()), "totals updated without a new list");
  ok((await calls()).filter((c) => c === "recoveryManageList").length === 0, "no rescan after the delete");

  // ---- delete older than ----
  await p.getByLabel("Days").fill("30");
  await p.getByRole("button", { name: "Delete older…" }).click();
  await wait();
  dlg = await p.getByRole("alertdialog").innerText();
  ok(/1 file, 5\.0 MB/.test(dlg) && /more than 30 days ago/.test(dlg), `older-than asks first with count and size: ${dlg.replace(/\s+/g, " ").slice(0, 160)}`);
  await p.getByRole("button", { name: "Cancel" }).last().click();
  await wait();

  // ---- right-click menu ----
  await rowOf("roster-sample.csv").first().click({ button: "right" });
  await wait();
  const menu = (await p.getByRole("menuitem").allInnerTexts()).join("|");
  ok(menu === "Open|Compare with the file on disk|Delete for good…", `row menu: ${menu}`);
  await shot("03-row-menu");
  await p.keyboard.press("Escape");
  await rowOf("open-now.csv").click({ button: "right" });
  await wait();
  ok(!(await p.getByRole("menuitem", { name: "Delete for good…" }).count()), "no Delete in the menu of a copy in use");
  await p.keyboard.press("Escape");
  await rowOf("gone-original.csv").click({ button: "right" });
  await wait();
  ok(!(await p.getByRole("menuitem", { name: /^Compare/ }).count()), "no Compare when the original is gone");
  await p.keyboard.press("Escape");

  // ---- open the folder: warns first ----
  await p.getByRole("button", { name: "Show folder…" }).click();
  await wait();
  dlg = await p.getByRole("alertdialog").innerText();
  ok(/not encrypted/.test(dlg), "Show folder warns the copies are not encrypted");
  ok(!(await calls()).some((c) => c.startsWith("recoveryManageOpenFolder")), "nothing opened yet");
  await p.getByRole("button", { name: "Unsaved work folder" }).click();
  await wait();
  ok((await calls()).includes("recoveryManageOpenFolder:unsaved"), "then the folder opens");

  // ---- compare and open ----
  const tabsBefore = await p.evaluate(() => window.__nde.tabs.length);
  await rowOf("roster-sample.csv").first().click({ button: "right" });
  await p.getByRole("menuitem", { name: "Compare with the file on disk" }).click();
  await wait(600);
  ok((await p.evaluate(() => window.__nde.tabs.length)) === tabsBefore + 2, "Compare opens the kept copy and the differences as two tabs");
  ok(!(await p.getByRole("button", { name: "Delete ticked…" }).count()), "and the window closes");

  await seed();
  await p.evaluate(() => window.__nde.reg.run("file.recoveryFiles"));
  await wait(500);
  await rowOf("roster-sample.csv").first().click({ button: "right" });
  await p.getByRole("menuitem", { name: "Open", exact: true }).click();
  await wait(600);
  ok((await p.evaluate(() => window.__nde.tabs.length)) === tabsBefore + 3, "Open brings a copy back as a new tab");

  // ---- the start-up dialog's Manage button ----
  await p.evaluate(() => {
    window.__nde.backend.recoveryList = async () => [{ index: 0, title: "budget-demo.csv", folder: "…\\Demo\\Money", saved: Math.floor(Date.now() / 1000), rows: 5, bytes: 2048 }];
  });
  await p.evaluate(() => window.__nde.reg.run("file.recover"));
  await wait(500);
  const start = await body();
  ok(/From …\\Demo\\Money/.test(start) && !/C:\\/.test(start), "the start-up dialog shows only the short folder");
  await shot("04-startup-dialog");
  await p.getByRole("button", { name: "Manage…" }).click();
  await wait(500);
  ok((await p.locator(".rec-list li").count()) === 7 && !/Recover unsaved work/.test(await body()), "Manage opens the Recovery files window");
  ok(errors.length === 0, `no page errors ${errors.join("; ")}`);
  await b.close();
  console.log(failed ? `${failed} FAILED` : "ALL PASSED");
  process.exit(failed ? 1 : 0);
})();
