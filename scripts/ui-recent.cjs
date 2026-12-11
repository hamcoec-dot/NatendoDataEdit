// UI test of File > Open recent against the vite dev server (browser stub).
// The stub's recent list: sample-1M.csv, 2025\Data\voters.csv,
// 2024\Data\voters.csv (same name, same folder name) and C:\precincts.csv
// (at the top of a drive).
// Then the long list: search, filters, remove, clear, a missing file.
// Run: (cd ui && npx vite --port 5208 --strictPort) then
// NODE_PATH=<folder with playwright> node scripts/ui-recent.cjs <screenshot dir> [url]
const { chromium } = require("playwright");
const path = require("path");
const out = process.argv[2];
const url = process.argv[3] || "http://localhost:5208";
(async () => {
  const b = await chromium.launch({ channel: "msedge" });
  const p = await b.newPage({ viewport: { width: 1360, height: 860 } });
  const errors = [];
  p.on("pageerror", (e) => errors.push(String(e)));
  await p.goto(url);
  await p.waitForTimeout(1000);
  let failed = 0;
  const ok = (cond, msg) => {
    if (!cond) failed++;
    console.log(`${cond ? "PASS" : "FAIL"} ${msg}`);
  };
  const tabs = () => p.$$eval(".tabs .tab", (e) => e.length);
  const dialog = "[role=dialog]:has(h2:has-text('Open recent'))";
  const item = (n) => `${dialog} li:nth-child(${n}) label`;
  const marked = (n) => p.isVisible(`${item(n)} .open`);
  const closeAll = async () => {
    for (let i = await tabs(); i > 0; i--) {
      await p.keyboard.press("Control+w");
      await p.waitForTimeout(300);
    }
  };

  // Start page: a middle-click opens the file and brings up the list.
  await p.click(".empty .recent li:nth-child(4) button", { button: "middle" });
  await p.waitForTimeout(1500);
  ok((await tabs()) === 1 && (await p.isVisible(dialog)), "start page middle-click opens a tab and shows the recent list");
  ok(await marked(4), "a file at the top of a drive is marked open");

  // Middle-clicks in the list: one new tab each, the list stays open.
  await p.click(item(3), { button: "middle" });
  await p.waitForTimeout(800);
  ok((await tabs()) === 2 && (await p.isVisible(dialog)), "middle-click opens 2024\\Data\\voters.csv and keeps the list open");
  ok((await marked(3)) && !(await marked(2)), "only the 2024 file is marked open, not 2025's file of the same name");
  await p.click(item(2), { button: "middle" });
  await p.waitForTimeout(800);
  ok((await tabs()) === 3, "middle-click opens 2025\\Data\\voters.csv too (not mistaken for the open 2024 one)");
  await p.waitForTimeout(300);
  const folders = await p.$$eval(".tabs .tab .tab-folder", (e) => e.map((x) => x.textContent.trim()));
  ok(folders.join("|") === "2024\\Data|2025\\Data", `same-named tabs show their folders (${folders.join(", ")})`);
  await p.click(item(3), { button: "middle" });
  await p.click(item(3), { button: "middle" });
  await p.waitForTimeout(800);
  ok((await tabs()) === 3, "middle-clicking an open file again does not open it twice");
  await p.screenshot({ path: path.join(out, "open-recent.png") });
  await p.keyboard.press("Escape");
  await p.waitForTimeout(200);
  ok(!(await p.isVisible(dialog)), "Esc closes the list after middle-clicks");
  await closeAll();

  // From the File menu, by keyboard: Down moves, Enter opens the focused file.
  await p.click("button:has-text('File')");
  ok(await p.isVisible("[role=menuitem]:has-text('Open recent')"), "File menu has Open recent");
  await p.click("[role=menuitem]:has-text('Open recent')");
  await p.waitForTimeout(300);
  ok(await p.isVisible(dialog), "the recent files list opens");
  ok(await p.isDisabled(`${dialog} button.primary`), "Open waits for a tick");
  await p.focus(`${item(1)} input`);
  await p.keyboard.press("ArrowDown");
  await p.keyboard.press("ArrowDown");
  ok(await p.$eval(`${item(3)} input`, (e) => e === document.activeElement), "Down moves to the next file");
  await p.keyboard.press("End");
  ok(await p.$eval(`${item(4)} input`, (e) => e === document.activeElement), "End moves to the last file");
  await p.keyboard.press("Home");
  await p.keyboard.press("ArrowDown");
  await p.keyboard.press("Enter");
  await p.waitForTimeout(800);
  ok((await tabs()) === 1 && !(await p.isVisible(dialog)), "Enter with nothing ticked opens the focused file");

  // Ticks: two files, one already open.
  await p.keyboard.press("Control+Shift+O");
  await p.waitForTimeout(300);
  ok(await marked(2), "the file opened by Enter is marked open");
  await p.click(`${item(2)} input`);
  await p.click(`${item(1)} input`);
  await p.click(`${dialog} button.primary`);
  await p.waitForTimeout(3000);
  ok((await tabs()) === 2 && !(await p.isVisible(dialog)), "ticked files open, the open one is not opened twice");

  // Double-click an open file: switches to it with a note.
  await p.keyboard.press("Control+Shift+O");
  await p.waitForTimeout(300);
  await p.dblclick(item(2));
  await p.waitForTimeout(800);
  ok((await tabs()) === 2, "double-clicking an open file switches to it, no second tab");
  ok(/already open/.test(await p.textContent("body")), "it says the file was already open");

  // Help > Mouse lists the middle-click.
  await p.keyboard.press("Alt+q");
  await p.keyboard.type("mouse");
  await p.waitForTimeout(200);
  await p.keyboard.press("Enter");
  await p.waitForTimeout(300);
  ok(/Middle-click them in the recent files list/.test(await p.textContent("body")), "Help > Mouse lists middle-click on recent files");
  await p.keyboard.press("Escape");
  await p.waitForTimeout(200);

  // Alt+Q finds it.
  await p.keyboard.press("Alt+q");
  await p.keyboard.type("recent files");
  await p.waitForTimeout(200);
  const top = await p.$$eval("#command-results [role=option]", (e) => e.slice(0, 3).map((x) => x.textContent.trim()));
  ok(/^Open recent/.test(top[0]), `Alt+Q "recent files" finds it (${top[0]})`);
  await p.keyboard.press("Escape");

  // The long list: 15 first, the rest by search.
  await p.waitForTimeout(300);
  await closeAll();
  await p.evaluate(() => window.__nde.backend.seedRecent(1000));
  const wait = (ms = 350) => p.waitForTimeout(ms);
  const rows = () => p.$$eval(`${dialog} .recent-list li`, (e) => e.length);
  const count = async () => (await p.textContent(`${dialog} .count`)).trim().replace(/\s+/g, " ");
  const box = `${dialog} .recent-search`;
  const open = async () => {
    await p.keyboard.press("Control+Shift+O");
    await wait(500);
  };
  const type = async (t) => {
    await p.fill(box, t);
    await wait();
  };
  await open();
  ok(await p.$eval(box, (e) => e === document.activeElement), "the search box has the focus");
  ok((await rows()) === 15 && /15 of 1004, type to search the rest/.test(await count()), `newest 15 first (${await count()})`);
  await p.screenshot({ path: path.join(out, "recent-first.png") });
  await type("turnout");
  ok((await rows()) === 200 && /800 more, keep typing/.test(await count()), `200 results and "N more" (${await count()})`);
  // Power search: OR, NOT, a wildcard, a field, a bad query, the help.
  const hint = async () => ((await p.isVisible(`${dialog} .qhint`)) ? (await p.textContent(`${dialog} .qhint`)).trim() : "");
  await type("turnout 999 OR precincts");
  ok((await rows()) === 2 && (await hint()) === "", `OR: (turnout AND 999) OR precincts finds 2 (${await rows()})`);
  await type('"turnout 99" NOT "turnout 995"');
  ok((await rows()) === 10, `NOT: 11 phrase matches minus one is 10 (${await rows()})`);
  await type("*99?.tsv");
  ok((await rows()) === 5, `wildcard *99?.tsv finds 5 (${await rows()})`);
  await type('ext:tsv "turnout 99"');
  ok((await rows()) === 6, `field: ext:tsv with a phrase finds 6 (${await rows()})`);
  await type("turnout or 999");
  ok((await rows()) === 0 && (await hint()) === "", "lower case or is a plain word (nothing has it)");
  await type('"turnout 99');
  ok((await hint()) === "Unclosed quote, searching as plain words" && /No recent file matches/.test(await count()), `a bad query gives the hint (${await hint()})`);
  await type("size:>1mb");
  ok(/size: works in Recovery files/.test(await hint()), `size: says where it works (${await hint()})`);
  await p.click(`${dialog} button[aria-label='Search help']`);
  const tip = await p.textContent(`${dialog} [role=note]`);
  ok(/roster OR ballots/.test(tip) && /turn\*out/.test(tip) && /ext:csv,tsv/.test(tip), "the ? help lists examples");
  await p.screenshot({ path: path.join(out, "recent-help.png") });
  await p.click(`${dialog} button[aria-label='Search help']`);
  await type("turnout");
  ok((await hint()) === "", "a good query clears the hint");
  await type("999 ARCHIVE turn");
  ok((await rows()) === 1, "words in any order, capitals and accents ignored, folder included");
  await p.screenshot({ path: path.join(out, "recent-search.png") });
  await p.click(`${item(1)} input`);
  await type("precincts");
  ok((await rows()) === 1 && /1 ticked/.test(await count()), "a tick survives a new search");
  await type("");
  await p.selectOption(`${dialog} select[aria-label='File type']`, "tsv");
  await wait();
  ok(/300 more/.test(await count()), `type filter (${await count()})`);
  await p.selectOption(`${dialog} select[aria-label='File type']`, "");
  await p.selectOption(`${dialog} select[aria-label='Last opened']`, "week");
  await wait();
  ok((await rows()) === 2, "last 7 days");
  await p.selectOption(`${dialog} select[aria-label='Last opened']`, "");
  await wait();
  await p.click(`${dialog} button:has-text('Remove from list')`);
  await wait();
  ok(/of 1003/.test(await count()), "Remove from list takes the ticked file off, though a search had hidden it");

  // Keyboard: search, Down into the list, Up back, the Menu key's menu.
  await type("precincts");
  await p.keyboard.press("ArrowDown");
  ok(await p.$eval(`${item(1)} input`, (e) => e === document.activeElement), "Down goes from the search box into the list");
  await p.keyboard.press("ArrowUp");
  ok(await p.$eval(box, (e) => e === document.activeElement), "Up goes back to the search box");
  await p.click(item(1), { button: "right" });
  await wait(200);
  await p.screenshot({ path: path.join(out, "recent-menu.png") });
  await p.keyboard.press("Escape");
  ok((await p.isVisible(dialog)) && !(await p.isVisible(".recent-menu")), "Esc closes the right-click menu, not the list");
  await p.click(item(1), { button: "right" });
  await p.click(".recent-menu [role=menuitem]:has-text('Remove from list')");
  await wait();
  ok(/No recent file matches/.test(await count()), "right-click Remove from list");
  await type("998 turnout");
  await p.focus(box);
  await p.keyboard.press("Enter");
  await wait(900);
  ok((await tabs()) === 1 && !(await p.isVisible(dialog)), "Enter in the search box opens the first found");
  await open();
  ok((await p.inputValue(box)) === "", "what was searched is not kept");

  // A missing file says so and offers Remove.
  await p.evaluate(() => window.__nde.backend.recentGone.add("C:/Elections/2025/Data/voters.csv"));
  await type("2025 voters");
  await p.dblclick(item(1));
  await wait(500);
  const ask = "[role=alertdialog]";
  ok(/voters.csv was not found/.test(await p.textContent(ask)), "a missing file says so");
  await p.click(`${ask} button:has-text('Remove from list')`);
  await wait(500);
  await open();
  await type("2025 voters");
  ok((await rows()) === 0, "and Remove takes it off the list");

  // Clear asks first.
  await p.click(`${dialog} button:has-text('Clear recent files')`);
  await wait();
  await p.screenshot({ path: path.join(out, "recent-clear.png") });
  await p.keyboard.press("Escape");
  await wait();
  await type("");
  ok((await rows()) === 15, "Cancel keeps the list");
  await p.click(`${dialog} button:has-text('Clear recent files')`);
  await p.click(`${ask} button:has-text('Clear the list')`);
  await wait(500);
  ok(/No recent files yet/.test(await count()), "Clear empties it");
  await p.keyboard.press("Escape");

  // Command search finds both.
  for (const [q, name] of [["clear recent", "Clear recent files"], ["remove from recent", "Remove files from the recent list"]]) {
    await p.keyboard.press("Alt+q");
    await p.keyboard.type(q);
    await wait(200);
    const found = await p.$$eval("#command-results [role=option]", (e) => e.slice(0, 3).map((x) => x.textContent));
    ok(found.some((t) => t.includes(name)), `Alt+Q "${q}" finds ${name}`);
    await p.keyboard.press("Escape");
  }

  // Start page: right-click removes.
  await p.reload();
  await p.waitForTimeout(1200);
  await p.click(".empty .recent li:nth-child(4) button", { button: "right" });
  await p.click(".recent-menu [role=menuitem]:has-text('Remove from list')");
  await wait();
  ok((await p.$$eval(".empty .recent li", (e) => e.length)) === 3, "start page right-click Remove from list");

  ok(errors.length === 0, `no page errors ${errors.join("; ")}`);
  await b.close();
  console.log(failed ? `${failed} FAILED` : "ALL PASS");
  process.exit(failed ? 1 : 0);
})();
