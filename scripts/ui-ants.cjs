// UI test of the moving copy/cut outline ("marching ants"): it shows on Ctrl+C and Ctrl+X just outside the
// copied cells (apart from the selection frame), moves, stays still with reduced motion, follows a scroll,
// and goes on Esc, typing, F2 and the paste of a cut; a paste of the tab's own copy keeps it, Undo clears it;
// typing in another tab leaves it; it stays still while the window is not focused; nothing paints after it has
// gone; high contrast still draws it.
// Run: (cd ui && npx vite --port 5197) then
// NODE_PATH=<folder with playwright> node scripts/ui-ants.cjs [screenshot dir] [url]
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
  const sel = (r, c, r2 = r, c2 = c) =>
    p.evaluate(([a, b2, c3, d]) => {
      window.__nde.grid.select({ row: a, col: b2 }, { row: c3, col: d });
      window.__nde.grid.focus();
    }, [r, c, r2, c2]).then(() => p.waitForTimeout(200));
  const clip = (t) => p.evaluate((x) => navigator.clipboard.writeText(x), t);
  const cell = (r, c) => p.evaluate(([a, b2]) => window.__nde.tab.cache.get(a, b2), [r, c]);
  const marks = () => p.evaluate(() => ({ copied: !!window.__nde.tab.copied, cut: !!window.__nde.tab.cut }));
  // The overlay (visible part of the active grid): a fingerprint of its pixels and how many are painted.
  const overlay = () =>
    p.evaluate(() => {
      const cs = [...document.querySelectorAll("canvas.ants")].filter((c) => c.offsetParent !== null);
      const c = cs[0];
      if (!c) return { n: -1, hash: 0 };
        if (!c.width || !c.height) return { n: 0, hash: 0 };
      const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      let hash = 0;
      for (let i = 3; i < d.length; i += 4) {
        if (d[i] > 0) {
          n++;
          hash = (hash * 31 + i * 7 + d[i - 1] + d[i - 2] * 3 + d[i - 3] * 5) | 0;
        }
      }
      return { n, hash };
    });
  // Is the overlay painted 1 px left of cell (r,c)'s left edge (outside the selection frame)?
  const outsideLeft = (r, c) =>
    p.evaluate(([row, col]) => {
      const cv = [...document.querySelectorAll("canvas.ants")].filter((x) => x.offsetParent !== null)[0];
      const pt = window.__nde.grid.cellPoint({ row, col });
      const box = cv.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      const x = Math.round((pt.x - 4 - box.left - 1) * dpr);
      const y = Math.round((pt.y - box.top - 6) * dpr);
      return cv.getContext("2d").getImageData(x, y, 1, 1).data[3] > 0;
    }, [r, c]);
  const paints = async (ms) => {
    await p.evaluate(() => (window.__ndeAntsLog = []));
    await p.waitForTimeout(ms);
    return p.evaluate(() => window.__ndeAntsLog.length);
  };

  // A table pasted in: 30 rows by 4 columns.
  await sel(0, 0);
  let t = "a\tb\tc\td\r\n";
  for (let i = 1; i < 30; i++) t += `${i}\tx${i}\ty${i}\tz${i}\r\n`;
  await clip(t);
  await p.keyboard.press("Control+v");
  await p.waitForTimeout(700);
  ok((await p.evaluate(() => window.__nde.tab.info.rows)) === 30, "the table is pasted in");
  ok((await overlay()).n === 0, "no outline before a copy");

  // One cell copied: the outline shows, outside the cell (apart from the selection frame), and moves.
  await sel(2, 1);
  await p.keyboard.press("Control+c");
  await p.waitForTimeout(400);
  const o1 = await overlay();
  ok(o1.n > 0, `Ctrl+C shows the outline (${o1.n} px)`);
  ok(await outsideLeft(2, 1), "the outline is drawn just outside the cell's edge, not on the selection frame");
  if (out) await p.screenshot({ path: path.join(out, "copy-outline.png"), clip: { x: 0, y: 60, width: 700, height: 260 } });
  await p.waitForTimeout(250);
  const o2 = await overlay();
  ok(o2.n > 0 && o2.hash !== o1.hash, "the outline moves");
  const n1 = await paints(1000);
  ok(n1 >= 8 && n1 <= 16, `about one step every 80 ms (${n1} paints in 1 s)`);
  const log = await p.evaluate(() => [...window.__ndeAntsLog].sort((a, b2) => a - b2));
  const med = log[Math.floor(log.length / 2)] ?? 0;
  const p95 = log[Math.floor(log.length * 0.95)] ?? 0;
  ok(p95 < 1, `an outline step is cheap (median ${med.toFixed(3)} ms, p95 ${p95.toFixed(3)} ms)`);

  // Another window takes the focus: the outline stays drawn but still; back, it moves again.
  await p.evaluate(() => window.dispatchEvent(new Event("blur")));
  await p.waitForTimeout(150);
  const b1 = await overlay();
  ok((await paints(1000)) === 0 && b1.n > 0 && (await overlay()).hash === b1.hash, "window not focused: the outline stays drawn, but still");
  await p.evaluate(() => window.dispatchEvent(new Event("focus")));
  ok((await paints(1000)) >= 5, "focus back: it moves again");

  // Esc takes it away, and nothing paints after.
  await p.keyboard.press("Escape");
  await p.waitForTimeout(200);
  ok((await overlay()).n === 0 && !(await marks()).copied, "Esc takes the outline away");
  ok((await paints(1000)) === 0, "nothing paints after Esc");

  // A block: copy, then typing a letter ends copy mode.
  await sel(1, 1, 3, 2);
  await p.keyboard.press("Control+c");
  await p.waitForTimeout(400);
  ok((await overlay()).n > 0, "a block's outline shows");
  await sel(10, 0);
  await p.keyboard.type("q");
  await p.waitForTimeout(300);
  ok(!(await marks()).copied && (await overlay()).n === 0, "typing in a cell takes the outline away");
  await p.keyboard.press("Escape");
  await p.waitForTimeout(200);

  // F2 ends it too.
  await sel(1, 1);
  await p.keyboard.press("Control+c");
  await p.waitForTimeout(400);
  await sel(12, 0);
  await p.keyboard.press("F2");
  await p.waitForTimeout(300);
  ok(!(await marks()).copied, "F2 takes the outline away");
  await p.keyboard.press("Escape");
  await p.waitForTimeout(200);

  // A paste of the tab's own copy keeps it (paste again), Undo of a paste clears it.
  await sel(1, 1, 2, 1);
  await p.keyboard.press("Control+c");
  await p.waitForTimeout(400);
  await sel(20, 3);
  await p.keyboard.press("Control+v");
  await p.waitForTimeout(600);
  ok((await cell(20, 3)) === "x1" && (await marks()).copied && (await overlay()).n > 0, "a paste of the copy keeps the outline");
  await sel(24, 3);
  await p.keyboard.press("Control+v");
  await p.waitForTimeout(600);
  ok((await cell(24, 3)) === "x1" && (await marks()).copied, "and it pastes again");
  await p.keyboard.press("Control+z");
  await p.waitForTimeout(600);
  ok(!(await marks()).copied && (await overlay()).n === 0, "Undo of the paste takes the outline away");

  // Something copied in another program since: a paste of that clears it.
  await sel(1, 1);
  await p.keyboard.press("Control+c");
  await p.waitForTimeout(400);
  await p.evaluate(() => window.__ndeClipFromOutside?.());
  await clip("other");
  await sel(26, 3);
  await p.keyboard.press("Control+v");
  await p.waitForTimeout(600);
  ok(!(await marks()).copied, "a paste of something copied elsewhere takes the outline away");

  // Cut: the outline shows and moves; the paste of the cut clears it.
  await sel(5, 2);
  await p.keyboard.press("Control+x");
  await p.waitForTimeout(400);
  const c1 = await overlay();
  ok((await marks()).cut && c1.n > 0, "Ctrl+X shows the outline");
  await p.waitForTimeout(250);
  ok((await overlay()).hash !== c1.hash, "the cut outline moves");
  await sel(5, 3);
  await p.keyboard.press("Control+v");
  await p.waitForTimeout(700);
  ok(!(await marks()).cut && (await overlay()).n === 0, "the paste of a cut takes the outline away");

  // It follows a scroll: scrolled off, it is not drawn; back, it is drawn on the cell again.
  await sel(1, 1);
  await p.keyboard.press("Control+c");
  await p.waitForTimeout(400);
  await p.evaluate(() => window.__nde.grid.scrollIntoView({ row: 29, col: 0 }));
  await p.mouse.move(600, 500);
  await p.mouse.wheel(0, 2000);
  await p.waitForTimeout(400);
  const scrolled = await overlay();
  await p.mouse.wheel(0, -4000);
  await p.waitForTimeout(400);
  ok((await outsideLeft(1, 1)) && (await overlay()).n > 0, `after a scroll the outline is back on the cell (scrolled: ${scrolled.n} px)`);

  // Typing in another tab leaves this tab's outline.
  const first = await p.evaluate(() => window.__nde.tab.id);
  await p.keyboard.press("Control+n");
  await p.waitForTimeout(800);
  await sel(0, 0);
  await p.keyboard.type("z");
  await p.keyboard.press("Enter");
  await p.waitForTimeout(400);
  const kept = await p.evaluate((id) => !!window.__nde.tabs?.find?.((x) => x.id === id)?.copied, first);
  ok(kept, "typing in another tab leaves this tab's outline");
  await p.keyboard.press("Control+PageUp");
  await p.waitForTimeout(500);

  // Reduced motion: drawn, but still.
  await p.emulateMedia({ reducedMotion: "reduce" });
  await sel(1, 1);
  await p.keyboard.press("Control+c");
  await p.waitForTimeout(400);
  const r1 = await overlay();
  ok(r1.n > 0, "with reduced motion the outline is drawn");
  ok((await paints(600)) === 0 && (await overlay()).hash === r1.hash, "and it stays still");
  await p.emulateMedia({ reducedMotion: "no-preference" });
  await p.waitForTimeout(300);
  ok((await paints(500)) > 2, "motion back on: it moves again");

  // High contrast: still drawn, still outside the cell.
  await p.emulateMedia({ forcedColors: "active" });
  await p.waitForTimeout(300);
  ok((await overlay()).n > 0 && (await outsideLeft(1, 1)), "high contrast: the outline is drawn outside the cell");
  if (out) await p.screenshot({ path: path.join(out, "copy-outline-contrast.png"), clip: { x: 0, y: 60, width: 700, height: 260 } });
  await p.emulateMedia({ forcedColors: "none" });
  await p.keyboard.press("Escape");

  ok(errors.length === 0, `no page errors ${errors.join(" | ")}`);
  console.log(failed ? `${failed} FAILED` : "ALL PASSED");
  await b.close();
  process.exit(failed ? 1 : 0);
})();
