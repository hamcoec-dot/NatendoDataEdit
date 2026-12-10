<script lang="ts">
  // Canvas grid. Draws only what is on screen (rows and columns are both
  // virtual), so a file with ten million rows draws as fast as one with ten.
  // The DOM holds just the canvas, two scrollbars and, while editing, one
  // text box over the active cell.
  import { TotalsCache, totalParts } from "./totalsRow";
  import { dateTip } from "./dates";
  import { gapBetween, seamWords } from "./shown.svelte";
  import { snapForward, snapMax, type Axis } from "./scrollsnap";
  import { onMount, tick, untrack } from "svelte";
  import type { Tab } from "./tab.svelte";
  import { ANTS_DASH, ANTS_MS, antsRect, nextStep, type Box } from "./ants";
  import { enterStep, prefs } from "./prefs.svelte";
  import { MAX_CUSTOM_ROWS } from "./rowheights";
  import { contains, rectOf, type Cell, type Rect, type Selection, touching, containsAny, MAX_AREAS, stepAcrossBlocks, stepInBlock } from "./selection";
  import { blockTarget, dropIndex, gapAt, onOutline } from "./dragmove";
  import type { ViewportData } from "./binary";
  import { backend, errorText, type ColumnTotal, type Dir } from "./backend";
  import { PALETTE } from "./views";
  import { localDays } from "./m8";
  import { codeColorCss, displayFor, formatCell, isDarkColor, linkOf, MAX_ROW_LINES, pickMatches, tickOf, toggled, wrapLines } from "./m9";
  import { barSpan, completion, scaleColour, scalePos, valueType, valueTypeFor } from "./m10";
  import { dayFirstCol, readNumberFor, typeBadge, typeName, typeOf as columnTypeOf } from "./readers";
  import { colLetters } from "./goto";
  import { invisibleRuns, xrayRuns } from "./invisible";
  import { insightText, pillParts } from "./insights";
  import { describeCheck } from "./lint";
  import { GhostLoader, visibleGhost } from "./ghosts";
  import { formulaHelp } from "./cellformula";
  import { FUNCTIONS } from "./m8";
  /** Odd spaces with View › Show invisible characters on. */
  const ODD_COLOR = "#f76b15";
  const GLOW_COLOR = "#ff2d95";
  /** The last X-ray counts said to the app (so it is told only when they change). */
  let lastXray = { cells: 0, cols: 0 };
  /** Mark value for a data-check problem (drawn red). */
  const PROBLEM = 255;
  const PROBLEM_COLOR = "#e5484d";
  const GHOST_COLOR = "#1a9a5b";
  /** Differences of a key-aware diff: changed cell, added row, removed row. */
  const DIFF_COLORS = ["#e8a317", "#1a9a5b", "#e5484d"];
  const DIFF_TIPS = ["Changed: the other file has another value (the What changed column of the result says what)", "Added: this row is only in the second file", "Removed: this row is not in the second file"];
  /** The ghost for a cell, unless the open Replace preview has it unticked (kept by the row's number). */
  function ghostAt(r: number, c: number): { number: number; after: string; cut: boolean } | undefined {
    return visibleGhost(tab.ghosts, tab.ghostSkip, r, c);
  }
  /** Corner mark on cells that differ from the file ("Show my edits"). */
  const EDIT_COLOR = "#f5a524";
  /** Find matches: a yellow that reads on light and dark grids. */
  const FIND_COLOR = "#ffd43b";
  /** Row flag colours 1-6 (red, orange, yellow, green, blue, purple). */
  const FLAG_COLORS = ["", "#e5484d", "#f76b15", "#e2b400", "#30a46c", "#0090ff", "#8e4ec6"];

  /** How numbers are read for the totals row (as the status bar does). */
  const TOTALS_READ = { decimal_comma: false, date_order: "mdy" as const };

  interface Props {
    /** The dotted line before shown row `row` was clicked (`count` rows are hidden there). */
    onSeam?: (row: number, x: number, y: number) => void;
    tab: Tab;
    /** Commit an edit of one cell (or, with `fill`, of every selected cell). */
    onCommit: (row: number, col: number, value: string, fill: boolean) => Promise<boolean>;
    /** `col`: the column under the pointer (the heading menu's Rename acts on it). */
    onContext: (x: number, y: number, area: "cell" | "row" | "col" | "corner" | "pill" | "type", col: number) => void;
    onMessage: (text: string) => void;
    /** The filter button on column `col`'s header was clicked (x, y: where
     *  to open its menu, in window coordinates). */
    onFilterButton?: (col: number, x: number, y: number) => void;
    /** The corner's button (Filter columns) was pressed. */
    onColumnsButton?: (x: number, y: number) => void;
    /** The fill handle was dragged `count` rows or columns in `dir`; `swap`
     *  (Ctrl held) switches between copying and continuing a series. */
    onFill?: (dir: Dir, count: number, swap: boolean) => void;
    /** The fill handle dragged back inside the selection: clear those cells. */
    onFillClear?: (r: { row: number; rows: number; col: number; cols: number }) => void;
    /** The fill handle was double-clicked: fill down as far as the data
     *  next to the selection goes. */
    onFillAuto?: () => void;
    /** Ctrl+click on a cell holding a web or e-mail address (checked). */
    onOpenLink?: (url: string) => void;
    /** Whole columns (rows) were dragged by their header: move `count` at
     *  `at` so they start at `to`. */
    onMoveCols?: (at: number, count: number, to: number) => void;
    onMoveRows?: (at: number, count: number, to: number) => void;
    /** The selected block was dragged by its outline to start at (row, col);
     *  `copy`: Ctrl was held, so copy it instead. */
    onMoveCells?: (from: Rect, row: number, col: number, copy: boolean) => void;
    /** A block dragged by its outline is over something outside the grid
     *  (the tab bar): the pointer's place, or null when it is back or the
     *  drag ended. */
    onCellsOver?: (clientX: number | null, clientY: number | null, kind?: "cols" | "rows" | "cells", shift?: boolean) => void;
    /** The block (or whole columns or rows) was let go outside the grid; `shift`: Shift was held. */
    onCellsDropOutside?: (from: Rect, clientX: number, clientY: number, shift: boolean, kind?: "cols" | "rows" | "cells") => void;
    /** An edit is opening in a cell of `tab` (typing, F2, double-click): copy mode ends there, as in Excel. */
    onEditStart?: (tab: Tab) => void;
    /** Ctrl+arrow (to the edge of the data), after Enter mode keeps an edit. */
    onJump?: (dir: "up" | "down" | "left" | "right", extend: boolean) => void;
    /** Double-click on a column heading: rename the column. */
    onRenameCol?: (col: number) => void;
    /** A click on a column's insight strip (its profile opens). */
    onInsight?: (col: number) => void;
    /** A click on the pattern pill in the strip: its leftover part ("0.6% differ") or its shape part. */
    onPill?: (col: number, part: "shape" | "rest", x: number, y: number) => void;
    /** X-ray: how many cells and columns with gremlins this screen shows (said after each draw that changes it). */
    onXray?: (cells: number, cols: number) => void;
    /** A double-click on a cell: true when it was used (no edit starts). */
    onActivate?: () => boolean;
    readOnly: boolean;
    /** The file is locked (File > Read-only): nothing may change. */
    locked?: boolean;
    /** The second pane of a split view: it scrolls on its own. */
    pane?: "main" | "split";
    /** Pixels at the bottom covered by something floating over the grid
     *  (the title-row question): the active cell scrolls clear of them. */
    bottomInset?: number;
    /** A click on a cell of the totals row (column -1: beside the columns). */
    onTotals?: (col: number, x: number, y: number) => void;
    /** New totals-row results arrived (AutoSum settles the columns it waited for). */
    onTotalsCame?: () => void;
  }
  let { onSeam, pane = "main", tab, onCommit, onContext, onMessage, onFilterButton, onColumnsButton, onFill, onFillAuto, onOpenLink, onMoveCols, onMoveRows, onMoveCells, onCellsOver, onCellsDropOutside, onRenameCol, onInsight, onPill, onXray, onActivate, onJump, onEditStart, onFillClear, readOnly, locked = false, bottomInset = 0, onTotals, onTotalsCame }: Props = $props();
  // Where this pane is scrolled to (a split view's second pane keeps its own).
  const view = $derived(pane === "split" ? tab.splitScroll : tab);


  let host: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  /** Hidden text box that holds keyboard focus for the grid, so typed text
   *  (including IME input) and paste arrive as normal text events. */
  let sink: HTMLTextAreaElement;
  let editor = $state<HTMLTextAreaElement>();
  let width = $state(0);
  let height = $state(0);
  let editing = $state<{ row: number; col: number; value: string; x: number; y: number; w: number; h: number } | null>(null);
  /** As in Excel: an edit started by typing is in "Enter mode", where the
   *  arrow keys finish it and move on; F2 or a double-click start "Edit
   *  mode", where they move inside the text. F2 switches between the two. */
  let enterMode = $state(false);
  /** Where a run of Tab presses started: Enter then goes to the next row in
   *  that column (like a typewriter's carriage return). */
  let tabStartCol: number | null = null;
  /** Set while Enter or Tab moves, so the run of Tabs is kept. */
  let advancing = false;
  let scrollTick = $state(0);

  const SCROLLBAR = 12;

  // ---- metrics -----------------------------------------------------------
  const fontPx = $derived(Math.round(prefs.data.fontSize * prefs.data.zoom));
  /** Height of a one-line row and of the heading's title line. */
  const lineH = $derived(Math.round(fontPx * 1.8) + 2);
  /** The column insight strip under the titles (View › Column insights). */
  const stripH = $derived(prefs.data.insights ? Math.round(fontPx * 1.2) + 6 : 0);
  /** Height of the heading band. */
  const headH = $derived(lineH + stripH);
  /** Extra height per extra line of text. */
  const textLineH = $derived(Math.round(fontPx * 1.35));
  // ---- row geometry: the ONLY place that knows how tall rows are -------------
  // Every other place asks `geom` (a scan test fails on any other use of the
  // old constant). With no custom height in force, each answer is the plain
  // `row * height` arithmetic of a grid whose rows are all alike.
  const uniformRowH = $derived(lineH + (Math.max(1, Math.min(MAX_ROW_LINES, tab.rowLines)) - 1) * textLineH);
  /** The custom heights in force, or null: none set (with rows hidden, by
   *  shown row once the engine has said where they are; see `heightsInForce`). */
  const customHeights = $derived.by(() => {
    void tab.version;
    return tab.heightsInForce();
  });
  const geom = {
    /** The row has a height of its own in force. */
    isCustom(r: number): boolean {
      const c = customHeights;
      return !!c && c.custom(r) !== null;
    },
    /** Text lines a row holds: the plain count, or what its own height gives. */
    lines(r: number, plain: number): number {
      const c = customHeights;
      const px = c ? c.custom(r) : null;
      return px === null || px === undefined ? plain : Math.max(1, Math.min(60, Math.floor((px - lineH) / textLineH) + 1));
    },
    /** One row's height. */
    h(r: number): number {
      const c = customHeights;
      return c ? c.heightOf(r, uniformRowH) : uniformRowH;
    },
    /** Distance from the top of row 0 to the top of row r. */
    top(r: number): number {
      const c = customHeights;
      return c ? c.offsetOf(r, uniformRowH) : r * uniformRowH;
    },
    /** Height of rows a..b-1. */
    between(a: number, b: number): number {
      const c = customHeights;
      return c ? c.offsetOf(b, uniformRowH) - c.offsetOf(a, uniformRowH) : (b - a) * uniformRowH;
    },
    /** The row at distance y from the top of row 0. */
    rowAt(y: number): number {
      const c = customHeights;
      return c ? c.rowAt(y, uniformRowH) : Math.floor(y / uniformRowH);
    },
    /** A scrollbar drag lands on a row's top: `value` pixels below row `from`. */
    snapScroll(value: number, from: number): number {
      const c = customHeights;
      if (!c) return Math.round(value / uniformRowH) * uniformRowH;
      const base = c.offsetOf(from, uniformRowH);
      const r = c.rowAt(base + Math.max(0, value), uniformRowH);
      const a = c.offsetOf(r, uniformRowH) - base;
      const b = c.offsetOf(r + 1, uniformRowH) - base;
      return value - a < b - value ? a : b;
    },
    /** A scroll step, wheel unit or edge margin: the plain row height. */
    get step(): number {
      return uniformRowH;
    },
    /** The most a tick box may be tall (it keeps to the plain row). */
    get tickRoom(): number {
      return uniformRowH - 6;
    },
  };
  // ---- end of row geometry ---------------------------------------------------
  const font = $derived(`${fontPx}px ${prefs.data.font}`);
  const headerFont = $derived(`600 ${fontPx}px ${prefs.data.font}`);
  let rowHeaderW = 56;

  function dataRows(): number {
    return Math.max(0, tab.info.rows - tab.firstRow);
  }
  function frozenRows(): number {
    return Math.min(tab.frozenRows, dataRows());
  }
  function frozenCols(): number {
    return Math.min(tab.frozenCols, tab.info.cols);
  }
  function bodyTop(): number {
    return headH + geom.between(tab.firstRow, tab.firstRow + frozenRows());
  }
  function bodyLeft(): number {
    return rowHeaderW + tab.columns.x(frozenCols());
  }
  function viewW(): number {
    return Math.max(0, width - SCROLLBAR);
  }
  function viewH(): number {
    return Math.max(0, height - SCROLLBAR);
  }
  /** The totals row's height (0 when off): two lines, the label and the numbers. */
  /** The plain height of a row of a new tab (one line), in pixels. */
  export function plainRowPx(): number {
    return lineH;
  }

  export function totalsHeight(): number {
    return tab.totalsOn && tab.info.cols > 0 ? Math.round(lineH * 1.7) : 0;
  }
  function inTotals(y: number): boolean {
    const th = totalsHeight();
    return th > 0 && y >= viewH() - th && y < viewH();
  }
  /** The shown column under `x`, -1 when none is. */
  function totalsCol(x: number): number {
    const cols = visibleCols();
    for (const c of shownCols(cols)) {
      const at = colX(c, cols);
      if (x >= at && x < at + tab.columns.width(c) && (c < cols.frozen.end || x >= bodyLeft())) return c;
    }
    return -1;
  }
  function shownCols(cols: { frozen: Span; body: Span }): number[] {
    const out: number[] = [];
    for (const span of [cols.frozen, cols.body]) for (let c = span.start; c < span.end; c++) if (tab.columns.width(c) > 0) out.push(c);
    return out;
  }

  const totals = new TotalsCache();
  /** The totals row, drawn over the bottom of the table. */
  function drawTotals(ctx: CanvasRenderingContext2D, w: number, h: number, cols: { frozen: Span; body: Span }): void {
    const th = totalsHeight();
    if (!th) {
      totals.stop();
      return;
    }
    const shown = shownCols(cols);
    if (tab.info.indexed && !tab.peeking) {
      const i = tab.info;
      const doc = tab.id;
      const header = tab.header;
      const data = `${doc}|${i.data_revision ?? 0}|${header}|${JSON.stringify(i.typed ?? null)}`;
      const key = `${data}|${i.history_pos}|${i.rows}|${i.total_rows}|${JSON.stringify(tab.filter ?? null)}`;
      totals.want(key, data, shown, (ask) => backend().columnTotals(doc, ask, header, TOTALS_READ), () => {
        redraw();
        onTotalsCame?.();
      });
    }
    const y = h - th;
    const first = y + th * 0.28;
    const second = y + th * 0.71;
    ctx.save();
    ctx.fillStyle = colors.header;
    ctx.fillRect(0, y, w, th);
    ctx.fillStyle = colors.accent;
    ctx.fillRect(0, y, w, 2);
    ctx.textBaseline = "middle";
    ctx.font = headerFont;
    ctx.fillStyle = colors.muted;
    ctx.fillText(totals.label(), rowHeaderW + 6, first);
    ctx.fillStyle = colors.text;
    ctx.fillText("\u03a3", rowHeaderW - 10 - ctx.measureText("\u03a3").width, second);
    ctx.font = font;
    for (const c of shown) {
      const frozen = c < cols.frozen.end;
      const x = colX(c, cols);
      const cw = tab.columns.width(c);
      const left = frozen ? x : Math.max(x, bodyLeft());
      const right = x + cw;
      if (right <= left) continue;
      ctx.save();
      ctx.beginPath();
      ctx.rect(left, y + th * 0.48, right - left, th * 0.52);
      ctx.clip();
      ctx.fillStyle = colors.border;
      ctx.fillRect(right - 1, y + th * 0.5, 1, th * 0.5);
      const got = totals.get(c);
      if (got) {
        const p = totalParts(got.total, tab.columns.totals.get(c));
        // Faded while a newer number is being worked out.
        ctx.globalAlpha = got.stale ? 0.4 : 1;
        const nameW = p.name ? ctx.measureText(p.name).width + 8 : 0;
        const valueW = ctx.measureText(p.value).width;
        if (nameW + valueW + 12 <= cw) {
          ctx.fillStyle = colors.muted;
          ctx.fillText(p.name, x + 6, second);
        }
        ctx.fillStyle = colors.text;
        ctx.fillText(p.value, Math.max(x + 6, x + cw - 7 - valueW), second);
      }
      ctx.restore();
    }
    ctx.fillStyle = colors.border;
    ctx.fillRect(rowHeaderW - 1, y, 1, th);
    ctx.restore();
  }

  // The two axes for snapping a reveal to whole rows and columns (scrollsnap.ts).
  const rowAxis: Axis = { start: (r) => geom.top(r), at: (y) => geom.rowAt(y) };
  const colAxis: Axis = { start: (c) => tab.columns.x(c), at: (x) => tab.columns.at(x) };
  /** Rows shown below the frozen rows, clear of anything floating at the bottom. */
  function rowsVis(): number {
    return viewH() - bodyTop() - bottomInset - totalsHeight();
  }
  function maxScrollY(): number {
    // Room to scroll the last rows clear of anything floating at the bottom, and
    // to the row boundary a snapped reveal of the last row lands on.
    const end = tab.firstRow + dataRows();
    return snapMax(rowAxis, Math.min(tab.firstRow + frozenRows(), end), end, rowsVis(), geom.step);
  }
  function maxScrollX(): number {
    return snapMax(colAxis, frozenCols(), tab.info.cols, viewW() - bodyLeft(), 40);
  }
  function clampScroll(): void {
    view.scrollY = Math.min(Math.max(0, view.scrollY), maxScrollY());
    view.scrollX = Math.min(Math.max(0, view.scrollX), maxScrollX());
  }

  /** Windows high contrast: custom codes' colours are not drawn. */
  const forced = matchMedia("(forced-colors: active)");
  // ---- theme colours (read from CSS so themes and accents just work) ----
  let colors = { bg: "#fff", surface: "#fff", border: "#ddd", text: "#000", muted: "#666", accent: "#1f7a6d", header: "#f3f4f6" };
  function readColors(): void {
    const s = getComputedStyle(document.documentElement);
    const v = (n: string, d: string) => s.getPropertyValue(n).trim() || d;
    colors = {
      bg: v("--bg", "#f6f7f9"),
      surface: v("--surface", "#fff"),
      border: v("--grid-line", v("--border", "#ddd")),
      text: v("--text", "#000"),
      muted: v("--muted", "#666"),
      accent: v("--accent", "#1f7a6d"),
      header: v("--header", "#f0f2f5"),
    };
  }

  // ---- drawing -------------------------------------------------------------
  let frame = 0;
  export function redraw(): void {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      // A test can set window.__ndeDrawLog = [] to collect the time each draw takes.
      const log = (window as unknown as { __ndeDrawLog?: number[] }).__ndeDrawLog;
      if (log) {
        const t0 = performance.now();
        draw();
        if (log.length < 5000) log.push(performance.now() - t0);
      } else draw();
    });
  }

  $effect(() => {
    // Redraw on any change the grid depends on.
    void tab.version;
    void tab.sel;
    void tab.header;
    void tab.frozenRows;
    void tab.frozenCols;
    void tab.filterButtons;
    void tab.info;
    void tab.banded;
    void tab.totalsOn;
    void tab.valueTypes;
    void tab.divider;
    void tab.scales;
    void tab.rowLines;
    void listCols;
    void font;
    void prefs.data.gridLines;
    void prefs.data.showInvisible;
    // X-ray glows are drawn from this: turning it on or off must redraw (it used to redraw only when something else did).
    void prefs.data.xray;
    void prefs.data.problemStyle;
    void prefs.data.showGhosts;
    void tab.diffOn;
    void tab.diffVersion;
    void tab.dateCheck;
    void tab.dateVersion;
    void tab.fillMarked;
    void tab.fillVersion;
    void tab.busy;
    void tab.ghostVersion;
    void prefs.data.alignNumbers;
    void prefs.data.colLetters;
    void prefs.data.insights;
    void tab.insights;
    void prefs.data.listArrows;
    void width;
    void height;
    untrack(redraw);
  });

  $effect(() => {
    void prefs.data.theme;
    void prefs.data.accent;
    untrack(() => {
      requestAnimationFrame(() => {
        readColors();
        redraw();
      });
    });
  });

  const displayText = (s: string) =>
    s.length > 0 && /[\r\n\t]/.test(s) ? s.replace(/\r\n|\r|\n/g, " ↵ ").replace(/\t/g, " ") : s;

  function colTitle(c: number): string {
    if (tab.header && tab.info.rows > 0) {
      const t = tab.cache.get(0, c);
      if (t !== undefined && t !== "") return displayText(t);
    }
    return String(c + 1);
  }

  interface Span {
    start: number;
    end: number;
    /** Screen position of `start`. */
    pos: number;
  }

  function visibleCols(): { frozen: Span; body: Span } {
    const fc = frozenCols();
    const frozen = { start: 0, end: fc, pos: rowHeaderW };
    const base = tab.columns.x(fc);
    let start = fc;
    let end = fc;
    if (tab.info.cols > fc) {
      start = Math.max(fc, tab.columns.at(base + view.scrollX));
      end = start;
      const right = base + view.scrollX + (viewW() - bodyLeft());
      while (end < tab.info.cols && tab.columns.x(end) < right) end++;
    }
    return { frozen, body: { start, end, pos: bodyLeft() + tab.columns.x(start) - base - view.scrollX } };
  }

  function visibleRows(): { frozen: Span; body: Span } {
    const off = tab.firstRow;
    const fr = frozenRows();
    const frozen = { start: off, end: off + fr, pos: headH };
    const bodyAt = geom.top(off + fr);
    const first = geom.rowAt(bodyAt + view.scrollY);
    const pos = bodyTop() - (bodyAt + view.scrollY - geom.top(first));
    // Rows until the bottom of the view is covered (one more, as ever).
    let end = first;
    for (let y = pos; end < tab.info.rows && y < viewH(); end++) y += geom.h(end);
    end = Math.min(tab.info.rows, end + 1);
    return {
      frozen,
      body: { start: Math.min(first, end), end, pos },
    };
  }

  function colX(c: number, cols: { frozen: Span; body: Span }): number {
    return c < cols.frozen.end
      ? rowHeaderW + tab.columns.x(c)
      : cols.body.pos + tab.columns.x(c) - tab.columns.x(cols.body.start);
  }

  function rowY(r: number, rows: { frozen: Span; body: Span }): number {
    return r < rows.frozen.end ? headH + geom.top(r) - geom.top(rows.frozen.start) : rows.body.pos + geom.top(r) - geom.top(rows.body.start);
  }

  function draw(): void {
    if (!canvas || width <= 0 || height <= 0) return;
    const dpr = window.devicePixelRatio || 1;
    const w = viewW();
    const h = viewH();
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
      canvas.style.width = `${w}px`;
      canvas.style.height = `${h}px`;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.font = headerFont;
    rowHeaderW = Math.max(48, Math.ceil(ctx.measureText("9".repeat(String(tab.info.total_rows ?? tab.info.rows).length)).width) + 24);
    clampScroll();

    const rows = visibleRows();
    const cols = visibleCols();
    // Fetch what is on screen plus a screen's worth ahead in each direction.
    const span = rows.body.end - rows.body.start;
    tab.cache.request(Math.max(0, rows.body.start - span), rows.body.end + span, cols.body.start, cols.body.end + 4);
    if (rows.frozen.end > rows.frozen.start || tab.header)
      tab.cache.request(0, Math.max(rows.frozen.end, 1), cols.body.start, cols.body.end + 4);
    if (cols.frozen.end > 0) tab.cache.request(rows.body.start, rows.body.end, 0, cols.frozen.end);

    ctx.fillStyle = colors.surface;
    ctx.fillRect(0, 0, w, h);
    ctx.textBaseline = "middle";

    const sel = tab.drawRect;
    const active = tab.cell;
    // The earlier blocks of a Ctrl+click selection that are on screen (only those are tested per cell).
    const extras = tab.extra.length
      ? touching(tab.extra, Math.min(rows.frozen.start, rows.body.start), Math.max(rows.frozen.end, rows.body.end), Math.min(cols.frozen.start, cols.body.start), Math.max(cols.frozen.end, cols.body.end))
      : [];
    const rowSpans = [rows.frozen, rows.body];
    const colSpans = [cols.frozen, cols.body];

    // Cells, region by region, each clipped to its own area.
    const top = [headH, bodyTop()];
    const left = [rowHeaderW, bodyLeft()];
    ctx.font = font;
    for (let ri = 0; ri < 2; ri++) {
      for (let ci = 0; ci < 2; ci++) {
        const rs = rowSpans[ri]!;
        const cs = colSpans[ci]!;
        if (rs.end <= rs.start || cs.end <= cs.start) continue;
        const clipX = left[ci]!;
        const clipY = top[ri]!;
        const clipW = ci === 0 ? bodyLeft() - rowHeaderW : w - bodyLeft();
        const clipH = ri === 0 ? bodyTop() - headH : h - bodyTop();
        ctx.save();
        ctx.beginPath();
        ctx.rect(clipX, clipY, clipW, clipH);
        ctx.clip();
        drawCells(ctx, rs, cs, sel, active, extras);
        ctx.restore();
      }
    }

    // Column headers.
    const lastHidden = lastBeforeHidden();
    const locked = new Set(tab.info.protected ?? []);
    ctx.font = headerFont;
    ctx.fillStyle = colors.header;
    ctx.fillRect(0, 0, w, headH);
    for (const [ci, cs] of colSpans.entries()) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(left[ci]!, 0, ci === 0 ? bodyLeft() - rowHeaderW : w - bodyLeft(), headH);
      ctx.clip();
      for (let c = cs.start; c < cs.end; c++) {
        const cw = tab.columns.width(c);
        if (cw === 0) continue;
        const x = colX(c, cols);
        const inSel = c >= sel.col && c < sel.col + sel.cols;
        if (inSel) {
          ctx.fillStyle = colors.accent;
          ctx.globalAlpha = 0.18;
          ctx.fillRect(x, 0, cw, headH);
          ctx.globalAlpha = 1;
        }
        ctx.fillStyle = inSel ? colors.text : colors.muted;
        const btn = tab.filterButtons || filtered.has(c) ? FILTER_BTN : 0;
        // With the filter buttons off, pointing at a heading shows a small
        // arrow that opens the column's menu (as in Google Sheets).
        const headArrow = !btn && hoverHead === c && cw > FILTER_BTN + 24;
        const room = btn || (headArrow ? FILTER_BTN : 0);
        const mark = c > 0 && tab.columns.isHidden(c - 1);
        const trailing = c === lastHidden;
        // A small arrow on the columns the rows are sorted by.
        const arrow = tab.sortArrow(c);
        const arrowW = arrow ? 12 : 0;
        if (arrow) {
          const ax = x + cw - room - (trailing ? MARK_W + 4 : 0) - 12;
          const s = Math.max(3, Math.round(fontPx * 0.28));
          const cy = lineH / 2;
          ctx.save();
          ctx.fillStyle = colors.accent;
          ctx.beginPath();
          if (arrow === "up") {
            ctx.moveTo(ax, cy + s / 2);
            ctx.lineTo(ax + s * 2, cy + s / 2);
            ctx.lineTo(ax + s, cy - s / 2 - 1);
          } else {
            ctx.moveTo(ax, cy - s / 2);
            ctx.lineTo(ax + s * 2, cy - s / 2);
            ctx.lineTo(ax + s, cy + s / 2 + 1);
          }
          ctx.closePath();
          ctx.fill();
          ctx.restore();
        }
        ctx.save();
        ctx.beginPath();
        ctx.rect(x + 4, 0, cw - 8 - room - arrowW - (trailing ? MARK_W + 4 : 0), headH);
        ctx.clip();
        let tx = x + 6 + (mark ? MARK_W : 0);
        if (locked.has(c)) {
          // A protected column: a small padlock before the title.
          drawLock(ctx, tx, lineH / 2);
          tx += 13;
        }
        if (prefs.data.colLetters) {
          // The column's letters first, in a quieter colour (View › Column letters).
          const letters = colLetters(c);
          ctx.fillStyle = colors.muted;
          ctx.fillText(letters, tx, lineH / 2);
          tx += ctx.measureText(letters).width + 6;
          ctx.fillStyle = inSel ? colors.text : colors.muted;
        }
        // What the person says the column holds: a small badge before the title (Text, Number, Date, Id).
        badgeRects.delete(c);
        const badge = tab.info.typed && tab.info.typed.length ? typeBadge(columnTypeOf(tab.info.typed, c)) : "";
        if (badge) {
          ctx.save();
          ctx.font = ctx.font.replace(/[\d.]+px/, "10px");
          const bw = ctx.measureText(badge).width + 8;
          ctx.fillStyle = colors.border;
          ctx.beginPath();
          ctx.roundRect(tx, lineH / 2 - 8, bw, 16, 4);
          ctx.fill();
          ctx.fillStyle = colors.accent;
          ctx.fillText(badge, tx + 4, lineH / 2);
          ctx.restore();
          badgeRects.set(c, [tx, tx + bw]);
          tx += bw + 5;
        }
        ctx.fillText(colTitle(c), tx, lineH / 2);
        ctx.restore();
        if (stripH) drawInsight(ctx, c, x, cw);
        if (btn) drawFilterButton(ctx, x + cw - btn - 2, filtered.has(c));
        if (headArrow) drawHeadArrow(ctx, x + cw - FILTER_BTN - 2);
        if (mark) drawHiddenMark(ctx, x + 5, true);
        if (trailing) drawHiddenMark(ctx, trailingMarkX(c) + 2, false);
        ctx.fillStyle = colors.border;
        ctx.fillRect(x + cw - 1, 0, 1, headH);
      }
      ctx.restore();
    }

    // Row headers.
    ctx.fillStyle = colors.header;
    ctx.fillRect(0, headH, rowHeaderW, h - headH);
    for (const [ri, rs] of rowSpans.entries()) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(0, top[ri]!, rowHeaderW, ri === 0 ? bodyTop() - headH : h - bodyTop());
      ctx.clip();
      for (let r = rs.start; r < rs.end; r++) {
        const y = rowY(r, rows);
        const rh = geom.h(r);
        const inSel = r >= sel.row && r < sel.row + sel.rows;
        if (inSel) {
          ctx.fillStyle = colors.accent;
          ctx.globalAlpha = 0.18;
          ctx.fillRect(0, y, rowHeaderW, rh);
          ctx.globalAlpha = 1;
        }
        // Filtered: row numbers in the accent colour, as a reminder that
        // rows are hidden in between.
        ctx.fillStyle = tab.info.filtered ? colors.accent : inSel ? colors.text : colors.muted;
        const label = rowLabel(r);
        ctx.fillText(label, rowHeaderW - 10 - ctx.measureText(label).width, y + rh / 2);
        // A dotted line where file rows are missing between two shown rows.
        if (gapAbove(r)) seamLine(ctx, y + 1);
        if (r === tab.info.rows - 1 && gapAbove(r + 1)) seamLine(ctx, y + rh - 2);
        const note = tab.rowNotes.get(r);
        if (note) {
          if (note.flag) {
            ctx.fillStyle = FLAG_COLORS[note.flag] ?? colors.accent;
            ctx.fillRect(0, y + 1, 5, rh - 2);
          }
          if (note.text) {
            ctx.fillStyle = colors.accent;
            ctx.beginPath();
            ctx.arc(11, y + rh / 2, 2.5, 0, Math.PI * 2);
            ctx.fill();
          }
        }
        ctx.fillStyle = colors.border;
        ctx.fillRect(0, y + rh - 1, rowHeaderW, 1);
      }
      ctx.restore();
    }
    // Corner and dividers.
    ctx.fillStyle = colors.header;
    ctx.fillRect(0, 0, rowHeaderW, headH);
    ctx.fillStyle = colors.border;
    ctx.fillRect(rowHeaderW - 1, 0, 1, h);
    ctx.fillRect(0, headH - 1, w, 1);
    if (frozenRows() > 0) {
      ctx.fillStyle = colors.accent;
      ctx.fillRect(0, bodyTop() - 2, w, 2);
    }
    if (frozenCols() > 0) {
      ctx.fillStyle = colors.accent;
      ctx.fillRect(bodyLeft() - 2, 0, 2, h);
    }
    if (tab.header && tab.info.rows > 0) {
      // The header row's own number, so it is clear row 1 is the titles.
      ctx.font = headerFont;
      ctx.fillStyle = colors.muted;
      ctx.fillText("1", rowHeaderW - 10 - ctx.measureText("1").width, lineH / 2);
    }
    // Filter columns, at the corner's left so row 1's number stays clear.
    if (onColumnsButton) drawFilterButton(ctx, CORNER_BTN_X, tab.columns.filtered.size > 0);
    drawFillHandle(ctx, w, h);
    drawAreas(ctx, w, h, extras);
    drawMove(ctx, w, h);
    drawTotals(ctx, w, h, cols);
    drawFreezeDrag(ctx, w, h);
    updateAnts(w, h);
    scrollTick++;
    positionEditor();
    wantMarks(rows, cols);
    wantFindHits(rows, cols);
    wantGhosts(rows, cols);
    wantDiff(rows, cols);
    wantDates(rows);
    wantFillMarks(rows);
    wantNotes(rows);
  }

  /** Ask which cells on screen match the find bar's search. */
  let findKey = "";
  function wantFindHits(rows: { frozen: Span; body: Span }, cols: { frozen: Span; body: Span }): void {
    const spec = tab.findSpec;
    if (!spec || !spec.pattern.text) {
      if (tab.findHits.size) tab.findHits = new Set();
      findKey = "";
      return;
    }
    const c0 = Math.min(cols.frozen.start, cols.body.start);
    const c1 = Math.max(cols.frozen.end, cols.body.end);
    const areas = [rows.frozen, rows.body].filter((a) => a.end > a.start);
    const key = `${tab.id}|${tab.version}|${tab.findVersion}|${areas.map((a) => `${a.start}-${a.end}`).join(",")}|${c0}-${c1}`;
    if (key === findKey) return;
    findKey = key;
    const t = tab;
    void Promise.all(areas.map((a) => backend().findMarks(t.id, spec, a.start, a.end - a.start, c0, c1 - c0)))
      .then((all) => {
        if (findKey !== key) return;
        const hits = new Set<string>();
        for (const list of all) for (const [r, c] of list) hits.add(`${r}:${c}`);
        t.findHits = hits;
        draw();
      })
      .catch(() => {
        // A bad pattern or a busy file: nothing lit; asked again on the next draw.
        if (findKey === key) findKey = "";
      });
  }

  // ---- ghost diff: what Replace all would change in the cells on screen ----------
  const ghostLoader = new GhostLoader({
    has: () => tab.ghosts.size > 0 || tab.ghostPartial,
    set: (m, partial) => {
      tab.ghosts = m;
      tab.ghostPartial = partial;
      tab.ghostVersion++;
      draw();
    },
  });
  function wantGhosts(rows: { frozen: Span; body: Span }, cols: { frozen: Span; body: Span }): void {
    const want = tab.ghostWant;
    // Off: no search or replacement, the toggle, or a write job running on this document (nothing is
    // drawn from a document about to change; it is asked again when the job ends).
    if (!want || !prefs.data.showGhosts || !want.spec.pattern.text || tab.busy) {
      ghostLoader.off();
      return;
    }
    const c0 = Math.min(cols.frozen.start, cols.body.start);
    const c1 = Math.max(cols.frozen.end, cols.body.end);
    const areas = [rows.frozen, rows.body].filter((a) => a.end > a.start);
    const base = JSON.stringify([tab.id, tab.version, tab.info.data_revision, want.spec, want.replacement]);
    const key = `${base}|${areas.map((a) => `${a.start}-${a.end}`).join(",")}|${c0}-${c1}`;
    const t = tab;
    const { spec, replacement } = want;
    ghostLoader.want(base, key, () => Promise.all(areas.map((a) => backend().replaceGhosts(t.id, spec, replacement, a.start, a.end - a.start, c0, c1 - c0))));
  }

  // ---- key-aware diff: the differences on screen, looked up by key in the engine ----
  let diffKey = "";
  let diffTimer: ReturnType<typeof setTimeout> | null = null;
  function wantDiff(rows: { frozen: Span; body: Span }, cols: { frozen: Span; body: Span }): void {
    if (!tab.diffOn) {
      if (tab.diffMarks.size || tab.diffOutOfDate) {
        tab.diffMarks = new Map();
        tab.diffOutOfDate = false;
        tab.diffVersion++;
      }
      diffKey = "";
      return;
    }
    const c0 = Math.min(cols.frozen.start, cols.body.start);
    const c1 = Math.max(cols.frozen.end, cols.body.end);
    const areas = [rows.frozen, rows.body].filter((a) => a.end > a.start);
    const key = `${tab.id}|${tab.version}|${tab.info.data_revision}|${tab.diffVersion}|${areas.map((a) => `${a.start}-${a.end}`).join(",")}|${c0}-${c1}`;
    if (key === diffKey) return;
    diffKey = key;
    const t = tab;
    if (diffTimer) clearTimeout(diffTimer);
    diffTimer = setTimeout(() => {
      diffTimer = null;
      if (diffKey !== key) return;
      void Promise.all(areas.map((a) => backend().diffMarks(t.id, a.start, a.end - a.start, c0, c1 - c0)))
        .then((all) => {
          // An answer for rows, data or a window that is no longer the one on screen is dropped.
          if (diffKey !== key) return;
          const m = new Map<string, number>();
          let out = false;
          for (const w of all) {
            out ||= w.out_of_date;
            for (const k of w.marks) m.set(`${k.row}:${k.col ?? "*"}`, k.kind);
          }
          t.diffMarks = m;
          t.diffOutOfDate = out;
          draw();
        })
        .catch(() => {
          if (diffKey === key) diffKey = "";
        });
    }, 60);
  }

  // ---- date radar: the ambiguous dates among the rows on screen ----------------
  /** Amber for a date that can be read two ways (not the red of a problem). */
  const DATE_AMBER = "#e69500";
  let dateKey = "";
  function wantDates(rows: { frozen: Span; body: Span }): void {
    const check = tab.dateCheck;
    if (!check) {
      if (tab.dateMarks.size) {
        tab.dateMarks = new Set();
        tab.dateVersion++;
      }
      dateKey = "";
      return;
    }
    const areas = [rows.frozen, rows.body].filter((a) => a.end > a.start);
    const key = `${tab.id}|${tab.version}|${tab.info.data_revision}|${check.col}|${tab.header}|${areas.map((a) => `${a.start}-${a.end}`).join(",")}`;
    if (key === dateKey) return;
    dateKey = key;
    const t = tab;
    void Promise.all(areas.map((a) => backend().dateMarks(t.id, check.col, t.header, a.start, a.end - a.start)))
      .then((all) => {
        if (dateKey !== key) return;
        t.dateMarks = new Set(all.flat());
        draw();
      })
      .catch(() => {
        // A busy file, or a column that no longer reads as dates: nothing lit.
        if (dateKey === key) {
          t.dateMarks = new Set();
          draw();
        }
      });
  }

  // ---- cells the last fill left blank on purpose (its stops) -----------------
  let fillKey = "";
  function wantFillMarks(rows: { frozen: Span; body: Span }): void {
    if (!tab.fillMarked) {
      if (tab.fillMarks.size) tab.fillMarks = new Set();
      fillKey = "";
      return;
    }
    const areas = [rows.frozen, rows.body].filter((a) => a.end > a.start);
    const key = `${tab.id}|${tab.version}|${tab.info.data_revision}|${tab.fillVersion}|${areas.map((a) => `${a.start}-${a.end}`).join(",")}`;
    if (key === fillKey) return;
    fillKey = key;
    const t = tab;
    void Promise.all(areas.map((a) => backend().fillMarks(t.id, a.start, a.end - a.start)))
      .then((all) => {
        if (fillKey !== key) return;
        t.fillMarks = new Set(all.flat().map(([r, c]) => `${r}:${c}`));
        draw();
      })
      .catch(() => {
        if (fillKey === key) {
          t.fillMarks = new Set();
          draw();
        }
      });
  }

  // ---- highlight rules -------------------------------------------------------
  /** What the marks on screen were asked for (rules, data, area). */
  let marksKey = "";
  // ---- notes and flags on rows ----------------------------------------------
  let notesKey = "";
  function wantNotes(rows: { frozen: Span; body: Span }): void {
    if (!tab.info.path) {
      if (tab.rowNotes.size) tab.rowNotes = new Map();
      return;
    }
    const areas = [rows.frozen, rows.body].filter((a) => a.end > a.start);
    const key = `${tab.version}|${tab.notesVersion}|${areas.map((a) => `${a.start}-${a.end}`).join(",")}`;
    if (key === notesKey) return;
    notesKey = key;
    const t = tab;
    void Promise.all(areas.map((a) => backend().noteMarks(t.id, a.start, a.end - a.start)))
      .then((all) => {
        if (notesKey !== key) return;
        const m = new Map<number, { flag: number; text: string }>();
        for (const list of all) for (const n of list) m.set(n.row, { flag: n.flag, text: n.text });
        const changed = m.size !== t.rowNotes.size || [...m].some(([k, v]) => t.rowNotes.get(k)?.flag !== v.flag || t.rowNotes.get(k)?.text !== v.text);
        t.rowNotes = m;
        if (changed) draw();
      })
      .catch(() => {
        // A file with no notes yet, or key columns gone: nothing to show.
      });
  }

  /** Ask the engine which cells on screen the highlight rules colour. */
  function wantMarks(rows: { frozen: Span; body: Span }, cols: { frozen: Span; body: Span }): void {
    const rules = tab.highlights;
    const checks = tab.checksMarked ? tab.checks : [];
    const edits = tab.showEdits;
    if (!rules.length && !checks.length && !edits) {
      if (tab.marks.size) tab.marks = new Map();
      if (tab.problems.size) {
        tab.problems = new Map();
        tab.problemsVersion++;
      }
      tab.edits.clear();
      marksKey = "";
      return;
    }
    const c0 = Math.min(cols.frozen.start, cols.body.start);
    const c1 = Math.max(cols.frozen.end, cols.body.end);
    const areas = [rows.frozen, rows.body].filter((a) => a.end > a.start);
    const key = `${tab.version}|${tab.highlightVersion}|${tab.checkVersion}|${checks.length}|${edits}|${tab.header}|${areas.map((a) => `${a.start}-${a.end}`).join(",")}|${c0}-${c1}`;
    if (key === marksKey) return;
    marksKey = key;
    const t = tab;
    const snapshot = $state.snapshot(rules);
    const read = { decimal_comma: false, date_order: "mdy" as const };
    const spec = { checks: $state.snapshot(checks), keep_first: t.header, read, now: localDays() };
    void Promise.all([
      ...areas.map((a) => (snapshot.length ? backend().highlights(t.id, a.start, a.end - a.start, c0, c1 - c0, snapshot, t.header, read) : Promise.resolve([]))),
      ...areas.map((a) => (spec.checks.length ? backend().checkMarks(t.id, a.start, a.end - a.start, c0, c1 - c0, spec) : Promise.resolve([]))),
      ...areas.map((a) => (edits ? backend().editedCells(t.id, a.start, a.end - a.start, c0, c1 - c0) : Promise.resolve([]))),
    ])
      .then((all) => {
        if (marksKey !== key) return;
        const m = new Map<string, number>();
        const pm = new Map<string, number>();
        const lists = all.slice(0, areas.length * 2) as ({ row: number; col?: number | null; check?: number } & ({ color: number } | object))[][];
        t.edits.clear();
        for (const list of all.slice(areas.length * 2) as [number, number][][]) for (const [row, col] of list) t.edits.add(`${row}:${col}`);
        lists.forEach((list, i) => {
          const problem = i >= areas.length;
          for (const k of list) {
            const id = `${k.row}:${k.col ?? "*"}`;
            if (problem) {
              m.set(id, PROBLEM);
              pm.set(id, k.check ?? 0);
            } else if (!m.has(id) && "color" in k) m.set(id, k.color);
          }
        });
        t.marks = m;
        t.problems = pm;
        t.problemsVersion++;
        draw();
      })
      .catch((e: unknown) => onMessage(errorText(e)));
  }

  // ---- fill handle -----------------------------------------------------------
  /** Where the fill handle is on screen (null when off screen). */
  let handle: { x: number; y: number } | null = null;
  /** While dragging the handle: how far, and which way. */
  /** Text widths and value types drawn before (see drawCells). */
  const widthCache = new Map<string, number>();
  let widthFont = "";
  const typeCache = new Map<string, ReturnType<typeof valueType>>();

  /** The column heading under the pointer (for its menu arrow). */
  let hoverHead: number | null = null;
  /** The canvas's tooltip (a link's address). */
  let tip = $state("");
  let fillTo = $state<{ dir: Dir; count: number; clear?: boolean } | null>(null);
  const HANDLE = 7;

  /** Screen box of cells r0..r1 × c0..c1, clamped to the view. */
  function screenBox(r0: number, c0: number, r1: number, c1: number, w: number, h: number) {
    const rows = visibleRows();
    const cols = visibleCols();
    const ry = (r: number) => (r < rows.body.start && r >= rows.frozen.end ? bodyTop() : r >= rows.body.end ? h + geom.step : rowY(r, rows));
    const cx = (c: number) => (c < cols.body.start && c >= cols.frozen.end ? bodyLeft() : c >= cols.body.end ? w + 40 : colX(c, cols));
    const x0 = cx(c0);
    const y0 = ry(r0);
    const x1 = c1 >= cols.body.end ? w + 40 : cx(c1) + tab.columns.width(c1);
    const y1 = r1 >= rows.body.end ? h + geom.step : ry(r1) + geom.h(r1);
    return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
  }

  /** An outline round each earlier block of a Ctrl+click selection. */
  function drawAreas(ctx: CanvasRenderingContext2D, w: number, h: number, extras: Rect[]): void {
    if (!extras.length) return;
    ctx.save();
    ctx.beginPath();
    ctx.rect(rowHeaderW, headH, w - rowHeaderW, h - headH);
    ctx.clip();
    ctx.strokeStyle = colors.accent;
    ctx.lineWidth = 2;
    for (const r of extras) {
      const b = screenBox(r.row, r.col, r.row + r.rows - 1, r.col + r.cols - 1, w, h);
      ctx.strokeRect(b.x + 1, b.y + 1, b.w - 2, b.h - 2);
    }
    ctx.restore();
  }

  function drawFillHandle(ctx: CanvasRenderingContext2D, w: number, h: number): void {
    handle = null;
    if (readOnly || locked || editing || tab.info.rows === 0 || tab.extra.length) return;
    const sel = tab.drawRect;
    const corner = cellRect({ row: sel.row + sel.rows - 1, col: sel.col + sel.cols - 1 });
    ctx.save();
    ctx.beginPath();
    ctx.rect(rowHeaderW, headH, w - rowHeaderW, h - headH);
    ctx.clip();
    if (fillTo?.clear) {
      // The cells that will be cleared, shaded.
      const f = fillTo;
      const r1 = sel.row + sel.rows - 1;
      const c1 = sel.col + sel.cols - 1;
      const b = f.dir === "up" ? screenBox(r1 - f.count + 1, sel.col, r1, c1, w, h) : screenBox(sel.row, c1 - f.count + 1, r1, c1, w, h);
      ctx.fillStyle = colors.muted;
      ctx.globalAlpha = 0.35;
      ctx.fillRect(b.x, b.y, b.w, b.h);
      ctx.globalAlpha = 1;
    } else if (fillTo && fillTo.count > 0) {
      const f = fillTo;
      const last = (n: number) => n - 1;
      const [r0, c0, r1, c1] =
        f.dir === "down"
          ? [sel.row + sel.rows, sel.col, sel.row + sel.rows + last(f.count), sel.col + last(sel.cols)]
          : f.dir === "up"
            ? [sel.row - f.count, sel.col, sel.row - 1, sel.col + last(sel.cols)]
            : f.dir === "right"
              ? [sel.row, sel.col + sel.cols, sel.row + last(sel.rows), sel.col + sel.cols + last(f.count)]
              : [sel.row, sel.col - f.count, sel.row + last(sel.rows), sel.col - 1];
      const b = screenBox(r0, c0, r1, c1, w, h);
      ctx.strokeStyle = colors.accent;
      ctx.setLineDash([4, 3]);
      ctx.lineWidth = 1.5;
      ctx.strokeRect(b.x + 1, b.y + 1, b.w - 2, b.h - 2);
      ctx.setLineDash([]);
    }
    if (corner) {
      const x = corner.x + corner.w - HANDLE / 2 - 1;
      const y = corner.y + corner.h - HANDLE / 2 - 1;
      ctx.fillStyle = colors.surface;
      ctx.fillRect(x - 1, y - 1, HANDLE + 2, HANDLE + 2);
      ctx.fillStyle = colors.accent;
      ctx.fillRect(x, y, HANDLE, HANDLE);
      handle = { x, y };
    }
    ctx.restore();
  }

  function onHandle(px: number, py: number): boolean {
    return !!handle && px >= handle.x - 3 && px <= handle.x + HANDLE + 3 && py >= handle.y - 3 && py <= handle.y + HANDLE + 3;
  }

  // ---- dragging columns, rows and blocks of cells to move them -------------
  /** A press on a selected header (or on the selection's outline) that may
   *  become a move; it starts once the pointer has gone a few pixels. */
  type Moving = {
    kind: "cols" | "rows" | "cells";
    from: Rect;
    startX: number;
    startY: number;
    active: boolean;
    /** Where the press was: the cell grabbed, or the header clicked. */
    grab: Cell;
    /** cols/rows: the index the block would start at; cells: top-left. */
    to: Cell | null;
    /** Pointer now, and its offset into the block when pressed (for the
     *  see-through copy that follows the pointer). */
    px: number;
    py: number;
    offset: number;
    /** Why this press cannot become a move (said when the drag starts). */
    refuse?: string;
    /** The pointer is over a place the block cannot go (hidden columns). */
    blocked?: boolean;
    /** The pointer is outside the grid (maybe over a tab). */
    outside?: boolean;
    /** Several blocks (gap #6): they can go onto another file's tab only. */
    multi?: boolean;
    /** The pointer outside the grid, last seen (Shift pressed or let go there says so again). */
    ox?: number;
    oy?: number;
  };
  let moving: Moving | null = null;
  const MOVE_SLOP = 4;

  function wholeColsSel(r: Rect): boolean {
    return tab.info.rows > 0 && r.row <= tab.firstRow && r.row + r.rows >= tab.info.rows;
  }
  function wholeRowsSel(r: Rect): boolean {
    return tab.info.cols > 0 && r.col === 0 && r.cols >= tab.info.cols;
  }

  /** The selection's outline on screen, where a block can be picked up. */
  function onSelOutline(px: number, py: number, anyBlocks = false): boolean {
    if (tab.extra.length && !anyBlocks) return false;
    const r = tab.drawRect;
    if (tab.info.rows === 0 || wholeColsSel(r) || wholeRowsSel(r)) return false;
    const b = screenBox(r.row, r.col, r.row + r.rows - 1, r.col + r.cols - 1, viewW(), viewH());
    return px >= rowHeaderW && py >= headH && onOutline(px, py, b);
  }

  /** Which side of the selection's outline (px, py) is on. */
  function outlineSide(px: number, py: number): "up" | "down" | "left" | "right" {
    const r = tab.drawRect;
    const b = screenBox(r.row, r.col, r.row + r.rows - 1, r.col + r.cols - 1, viewW(), viewH());
    const d: [number, "up" | "down" | "left" | "right"][] = [
      [Math.abs(py - b.y), "up"],
      [Math.abs(py - (b.y + b.h)), "down"],
      [Math.abs(px - b.x), "left"],
      [Math.abs(px - (b.x + b.w)), "right"],
    ];
    return d.sort((p, q) => p[0] - q[0])[0]![1];
  }

  /** Where the drag would put things with the pointer at (px, py). */
  function moveTarget(m: Moving, px: number, py: number): Cell | null {
    const x = Math.min(Math.max(px, rowHeaderW), viewW() - 1);
    const y = Math.min(Math.max(py, headH), viewH() - 1);
    if (m.kind === "cols") {
      const h = hit(x, headH - 1);
      if (h.area !== "col") return null;
      const left = colX(h.col, visibleCols());
      const to = dropIndex(m.from.col, m.from.cols, gapAt(h.col, x - left, tab.columns.width(h.col)), tab.info.cols);
      return to === null ? null : { row: 0, col: to };
    }
    if (m.kind === "rows") {
      const h = hit(1, y);
      if (h.area !== "row") return null;
      const top = rowY(h.row, visibleRows());
      const to = dropIndex(m.from.row, m.from.rows, gapAt(h.row, y - top, geom.h(h.row)), tab.info.rows, tab.firstRow);
      return to === null ? null : { row: to, col: 0 };
    }
    const h = hit(x, y);
    if (h.area !== "cell") return m.to;
    const t = blockTarget(m.from, m.grab, h, tab.info.rows, tab.info.cols, tab.firstRow);
    // Never write over cells the user cannot see.
    m.blocked = tab.columns.hiddenIn(t.col, t.col + m.from.cols);
    if (m.blocked) return null;
    return t.row === m.from.row && t.col === m.from.col ? null : t;
  }

  function drawMove(ctx: CanvasRenderingContext2D, w: number, h: number): void {
    const m = moving;
    if (!m?.active) return;
    // A see-through band the size of what is dragged follows the pointer.
    if (m.kind === "cols") {
      const bw = Math.min(w, tab.columns.x(m.from.col + m.from.cols) - tab.columns.x(m.from.col));
      ctx.save();
      ctx.fillStyle = colors.accent;
      ctx.globalAlpha = 0.15;
      ctx.fillRect(m.px - m.offset, 0, bw, h);
      ctx.restore();
    } else if (m.kind === "rows") {
      const bh = Math.min(h, geom.between(m.from.row, m.from.row + m.from.rows));
      ctx.save();
      ctx.fillStyle = colors.accent;
      ctx.globalAlpha = 0.15;
      ctx.fillRect(0, m.py - m.offset, w, bh);
      ctx.restore();
    }
    if (!m.to) return;
    ctx.save();
    ctx.fillStyle = colors.accent;
    ctx.strokeStyle = colors.accent;
    if (m.kind === "cols") {
      // A bar at the gap the columns go into.
      const gap = m.to.col < m.from.col ? m.to.col : m.to.col + m.from.cols;
      const cols = visibleCols();
      const x = gap >= tab.info.cols ? colX(gap - 1, cols) + tab.columns.width(gap - 1) : colX(gap, cols);
      if (x >= rowHeaderW - 2 && x <= w + 2) ctx.fillRect(x - 2, 0, 4, h);
    } else if (m.kind === "rows") {
      const gap = m.to.row < m.from.row ? m.to.row : m.to.row + m.from.rows;
      const rows = visibleRows();
      const y = gap >= tab.info.rows ? rowY(gap - 1, rows) + geom.h(gap - 1) : rowY(gap, rows);
      if (y >= headH - 2 && y <= h + 2) ctx.fillRect(0, y - 2, w, 4);
    } else {
      ctx.beginPath();
      ctx.rect(rowHeaderW, headH, w - rowHeaderW, h - headH);
      ctx.clip();
      const b = screenBox(m.to.row, m.to.col, m.to.row + m.from.rows - 1, m.to.col + m.from.cols - 1, w, h);
      ctx.globalAlpha = 0.12;
      ctx.fillRect(b.x, b.y, b.w, b.h);
      ctx.globalAlpha = 1;
      ctx.setLineDash([4, 3]);
      ctx.lineWidth = 2;
      ctx.strokeRect(b.x + 1, b.y + 1, b.w - 2, b.h - 2);
    }
    ctx.restore();
  }

  // ---- the copy/cut outline ("marching ants") ----------------------------------
  // Painted on its own canvas over the grid: each step of the animation repaints
  // only that thin line, never the grid. draw() works out where it goes, so it
  // follows every scroll, zoom, resize and freeze the moment the grid does.
  let antsCanvas: HTMLCanvasElement;
  /** Where the outline is (stroke rectangle) and the cell area it is clipped to; null when none shows. */
  let ants: { rect: Box; clip: Box } | null = null;
  let antsStep = 0;
  let antsTimer = 0;
  let antsFrame = 0;
  /** Windows "Animation effects" off: the outline stays still. */
  const stillMotion = matchMedia("(prefers-reduced-motion: reduce)");

  /** Where the outline of what Cut marked (until it is pasted) or Copy copied (until Esc, typing, the next
   *  copy or change) goes on screen. Copy marks one block only. */
  function placeAnts(w: number, h: number): void {
    const c = tab.cut?.rect ?? tab.copied;
    if (!c) {
      ants = null;
      return;
    }
    const rows = visibleRows();
    const cols = visibleCols();
    // Cell area only: never over the headings, row numbers, totals row or anything floating at the bottom;
    // a block wholly below the frozen rows (right of the frozen columns) never reaches over them.
    const top = c.row >= rows.frozen.end ? bodyTop() : headH;
    const left = c.col >= cols.frozen.end ? bodyLeft() : rowHeaderW;
    const clip = { x: left, y: top, w: w - left, h: h - bottomInset - totalsHeight() - top };
    const b = screenBox(c.row, c.col, c.row + c.rows - 1, c.col + c.cols - 1, w, h);
    // Scrolled away to the left or top: that side stays open.
    const openLeft = c.col >= cols.frozen.end && c.col < cols.body.start;
    const openTop = c.row >= rows.frozen.end && c.row < rows.body.start;
    const rect = antsRect(b, clip, openLeft, openTop);
    ants = rect ? { rect, clip } : null;
  }

  /** The overlay covers only the part of the cell area the outline is in (a small canvas for a small block),
   *  so each step of the animation uploads and composites as little as it can. */
  let antsArea: Box | null = null;
  function paintAnts(): void {
    if (!antsCanvas) return;
    const ctx = antsCanvas.getContext("2d");
    if (!ctx) return;
    // A test can set window.__ndeAntsLog = [] to collect the time each paint takes.
    const log = (window as unknown as { __ndeAntsLog?: number[] }).__ndeAntsLog;
    const t0 = log ? performance.now() : 0;
    const dpr = window.devicePixelRatio || 1;
    const a = ants;
    // The outline's 2 px line and the clip, as one box in whole pixels.
    let area: Box | null = null;
    if (a) {
      const x0 = Math.floor(Math.max(a.rect.x - 2, a.clip.x));
      const y0 = Math.floor(Math.max(a.rect.y - 2, a.clip.y));
      const x1 = Math.ceil(Math.min(a.rect.x + a.rect.w + 2, a.clip.x + a.clip.w));
      const y1 = Math.ceil(Math.min(a.rect.y + a.rect.h + 2, a.clip.y + a.clip.h));
      if (x1 > x0 && y1 > y0) area = { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
    }
    const pw = area ? Math.round(area.w * dpr) : 0;
    const ph = area ? Math.round(area.h * dpr) : 0;
    const was = antsArea;
    if (antsCanvas.width !== pw || antsCanvas.height !== ph) {
      // (Setting the size also clears it.)
      antsCanvas.width = pw;
      antsCanvas.height = ph;
    } else if (pw && ph) ctx.clearRect(0, 0, pw, ph);
    if (!area || was?.x !== area.x || was.y !== area.y || was.w !== area.w || was.h !== area.h) {
      antsCanvas.style.left = `${area?.x ?? 0}px`;
      antsCanvas.style.top = `${area?.y ?? 0}px`;
      antsCanvas.style.width = `${area?.w ?? 0}px`;
      antsCanvas.style.height = `${area?.h ?? 0}px`;
    }
    antsArea = area;
    if (a && area) {
      const r = a.rect;
      ctx.setTransform(dpr, 0, 0, dpr, -area.x * dpr, -area.y * dpr);
      ctx.save();
      ctx.beginPath();
      ctx.rect(a.clip.x, a.clip.y, a.clip.w, a.clip.h);
      ctx.clip();
      ctx.lineWidth = 2;
      // High contrast: the system's own text colour on its window colour (the selection frame uses Highlight).
      const hc = forced.matches;
      ctx.setLineDash([]);
      ctx.strokeStyle = hc ? "Canvas" : colors.surface;
      ctx.strokeRect(r.x, r.y, r.w, r.h);
      ctx.setLineDash([ANTS_DASH, ANTS_DASH]);
      ctx.lineDashOffset = -antsStep;
      ctx.strokeStyle = hc ? "CanvasText" : colors.accent;
      ctx.strokeRect(r.x, r.y, r.w, r.h);
      ctx.restore();
    }
    if (log && log.length < 5000) log.push(performance.now() - t0);
  }

  /** False while another window has the focus: the outline stays drawn, but still. */
  let windowFocused = true;
  function antsMoving(): boolean {
    return !!ants && windowFocused && !stillMotion.matches && !document.hidden;
  }
  /** One step every ANTS_MS (a timer, then one frame), only while an outline shows and may move. */
  function runAnts(): void {
    if (antsTimer || antsFrame || !antsMoving()) return;
    antsTimer = window.setTimeout(() => {
      antsTimer = 0;
      antsFrame = requestAnimationFrame(() => {
        antsFrame = 0;
        if (!antsMoving()) return;
        antsStep = nextStep(antsStep);
        paintAnts();
        runAnts();
      });
    }, ANTS_MS);
  }
  function stopAnts(): void {
    if (antsTimer) clearTimeout(antsTimer);
    if (antsFrame) cancelAnimationFrame(antsFrame);
    antsTimer = 0;
    antsFrame = 0;
  }
  /** After each grid draw: the outline moves with the grid, and the steps run only while it shows. */
  function updateAnts(w: number, h: number): void {
    placeAnts(w, h);
    paintAnts();
    if (antsMoving()) runAnts();
    else stopAnts();
  }

  function cancelMove(): void {
    if (!moving && !freezing) return;
    if (moving?.outside) onCellsOver?.(null, null);
    moving = null;
    freezing = null;
    cursor = "default";
    redraw();
  }

  // ---- hidden columns: a mark on the header beside them; a click shows them
  const MARK_W = 10;

  /** A small arrow at x pointing at hidden columns (left, or right). */
  function drawHiddenMark(ctx: CanvasRenderingContext2D, x: number, left: boolean): void {
    const y = lineH / 2;
    const s = Math.max(3, Math.round(fontPx * 0.3));
    const tip = left ? x : x + s;
    const back = left ? x + s : x;
    ctx.save();
    ctx.fillStyle = colors.accent;
    ctx.beginPath();
    ctx.moveTo(back, y - s);
    ctx.lineTo(tip, y);
    ctx.lineTo(back, y + s);
    ctx.closePath();
    ctx.fill();
    ctx.restore();
  }

  /** The last shown column when every column after it is hidden, else -1. */
  function lastBeforeHidden(): number {
    const n = tab.info.cols;
    if (n === 0 || !tab.columns.isHidden(n - 1)) return -1;
    let c = n - 1;
    while (c >= 0 && tab.columns.isHidden(c)) c--;
    return c;
  }

  /** Where the trailing-hidden mark sits on column `c`'s heading: left of
   *  its filter button, so the two never overlap. */
  function trailingMarkX(c: number): number {
    const btn = tab.filterButtons || filtered.has(c) ? FILTER_BTN : 0;
    return colX(c, visibleCols()) + tab.columns.width(c) - btn - 6 - MARK_W;
  }

  /** The hidden columns next to the header mark at (px, py), or null. */
  function hiddenAt(px: number, py: number, col: number): { from: number; to: number } | null {
    if (py >= headH || col < 0) return null;
    if (col > 0 && tab.columns.isHidden(col - 1)) {
      const left = colX(col, visibleCols());
      if (px > left + 4 && px <= left + 4 + MARK_W) {
        let from = col - 1;
        while (from > 0 && tab.columns.isHidden(from - 1)) from--;
        return { from, to: col };
      }
    }
    if (col === lastBeforeHidden()) {
      const x = trailingMarkX(col);
      if (px >= x && px <= x + MARK_W) return { from: col + 1, to: tab.info.cols };
    }
    return null;
  }

  // ---- dragging the corner's edges to freeze rows or columns ---------------
  /** Frozen rows (or columns) the drag would leave, by pointer position. */
  let freezing: { kind: "rows" | "cols"; n: number } | null = null;

  function onFreezeEdge(px: number, py: number): "rows" | "cols" | null {
    if (px < rowHeaderW && py < headH) {
      if (py >= headH - 4) return "rows";
      if (px >= rowHeaderW - 4) return "cols";
      return null;
    }
    // With rows frozen, their line in the row numbers can be dragged too.
    if (frozenRows() > 0 && px < rowHeaderW && py >= bodyTop() - 2 && py <= bodyTop()) return "rows";
    return null;
  }

  function freezeCount(kind: "rows" | "cols", px: number, py: number): number {
    if (kind === "rows") {
      // The count of rows whose bottom edge is nearest the pointer, leaving room below.
      const off = tab.firstRow;
      const room = viewH() - headH - geom.step;
      let n = 0;
      let best = Math.abs(py - headH);
      for (let k = 1; k <= dataRows() && geom.between(off, off + k) <= room; k++) {
        const d = Math.abs(py - headH - geom.between(off, off + k));
        if (d < best) {
          best = d;
          n = k;
        }
      }
      return n;
    }
    const x = px - rowHeaderW;
    if (x <= 0 || tab.info.cols === 0) return 0;
    const c = tab.columns.at(x);
    const n = x - tab.columns.x(c) < tab.columns.width(c) / 2 ? c : c + 1;
    // Keep some room on the right to scroll the rest.
    let most = n;
    while (most > 0 && rowHeaderW + tab.columns.x(most) > viewW() - 40) most--;
    return Math.min(n, most, tab.info.cols);
  }

  function drawFreezeDrag(ctx: CanvasRenderingContext2D, w: number, h: number): void {
    const f = freezing;
    if (!f) return;
    ctx.save();
    ctx.fillStyle = colors.accent;
    ctx.globalAlpha = 0.7;
    if (f.kind === "rows") ctx.fillRect(0, headH + geom.between(tab.firstRow, tab.firstRow + f.n) - 2, w, 4);
    else ctx.fillRect(rowHeaderW + tab.columns.x(f.n) - 2, 0, 4, h);
    ctx.restore();
  }

  /** The fill a pointer over cell (row, col) asks for: along the axis it
   *  moved furthest from the selection, as Excel does. */
  function fillTarget(row: number, col: number): { dir: Dir; count: number; clear?: boolean } | null {
    const s = tab.drawRect;
    // Dragged back inside the selection: the cells passed over are cleared
    // (as in Excel), from the bottom (or the right) up to the pointer.
    if (row >= s.row && row < s.row + s.rows && col >= s.col && col < s.col + s.cols) {
      const backRows = s.row + s.rows - 1 - row;
      const backCols = s.col + s.cols - 1 - col;
      if (backRows > 0 && backRows >= backCols) return { dir: "up", count: backRows, clear: true };
      if (backCols > 0) return { dir: "left", count: backCols, clear: true };
      return null;
    }
    const down = row - (s.row + s.rows - 1);
    const up = s.row - row;
    const right = col - (s.col + s.cols - 1);
    const left = s.col - col;
    const v = Math.max(down, up, 0);
    const hz = Math.max(right, left, 0);
    if (v === 0 && hz === 0) return null;
    if (v >= hz) return down > 0 ? { dir: "down", count: down } : { dir: "up", count: Math.min(up, s.row - tab.firstRow) };
    return right > 0 ? { dir: "right", count: right } : { dir: "left", count: Math.min(left, s.col) };
  }

  /** Columns with a "list" data check: their cells offer a pick list. */
  const listCols = $derived(new Map(tab.checks.flatMap((k) => (k.kind.type === "list" && k.col !== null ? [[k.col, k.kind.values] as const] : []))));

  /** Width of the pick-list arrow at the right of the active cell. */
  const PICK_BTN = 16;

  /** Column `c`'s insight strip: a tiny bar chart, then "92% · 1.2k". */
  /** The pattern pill's text widths, measured once per column width, font and figures (not every frame). */
  const pillCache = new Map<number, { key: string; w1: number; w2: number }>();
  /** Where each column's pill was drawn last (canvas pixels): [start, end of the shape part = start of the rest, end]. */
  const pillRects = new Map<number, [number, number, number]>();
  /** Where each column's type badge was drawn last (canvas pixels): [start, end]. */
  const badgeRects = new Map<number, [number, number]>();
  /** Which column's type badge the canvas point `x` is on (in the title row), if any. */
  function badgeAt(c: number, x: number): boolean {
    const r = badgeRects.get(c);
    return !!r && x >= r[0] && x <= r[1];
  }
  /** Which part of column `c`'s pill the canvas point `x` is on, if any. */
  function pillAt(c: number, x: number): "shape" | "rest" | null {
    const r = pillRects.get(c);
    if (!r || x < r[0] || x > r[2]) return null;
    return x < r[1] ? "shape" : "rest";
  }
  function drawInsight(ctx: CanvasRenderingContext2D, c: number, x: number, cw: number): void {
    const ins = tab.insights;
    const i = ins?.byCol.get(c);
    const top = lineH;
    ctx.fillStyle = colors.border;
    ctx.fillRect(x + 4, top, cw - 9, 1);
    if (!ins || !i || cw < 24) return;
    ctx.save();
    ctx.beginPath();
    ctx.rect(x + 4, top, cw - 9, stripH);
    ctx.clip();
    const barsH = stripH - 8;
    const n = Math.max(1, i.bars.length);
    const bw = Math.max(2, Math.min(5, Math.floor((cw * 0.35) / n)));
    let bx = x + 6;
    ctx.fillStyle = colors.accent;
    ctx.globalAlpha = 0.7;
    for (const b of i.bars) {
      const h = Math.max(1, Math.round(b * barsH));
      ctx.fillRect(bx, top + 4 + barsH - h, bw - 1, h);
      bx += bw;
    }
    ctx.globalAlpha = 1;
    // A thin line under the chart: how full the column is.
    ctx.fillStyle = colors.muted;
    ctx.globalAlpha = 0.25;
    ctx.fillRect(x + 6, top + stripH - 3, cw - 13, 2);
    ctx.globalAlpha = 1;
    ctx.fillStyle = colors.accent;
    ctx.fillRect(x + 6, top + stripH - 3, Math.round((cw - 13) * i.filled), 2);
    ctx.font = `${Math.max(9, Math.round(fontPx * 0.8))}px ${prefs.data.font}`;
    ctx.fillStyle = colors.muted;
    const text = insightText(i, ins.sampled, ins.rows);
    ctx.fillText(text, bx + 4, top + (stripH - 2) / 2);
    // The pattern pill, right-aligned, when it fits beside the figures; not for figures of rows that have
    // changed since (the strip is worked out again a moment after an edit).
    pillRects.delete(c);
    const pp = ins.revision === undefined || tab.info.data_revision === undefined || ins.revision === tab.info.data_revision ? pillParts(i, ins.sampled, ins.rows) : null;
    if (pp) {
      const key = `${cw}|${fontPx}|${pp.shape}|${pp.rest}|${prefs.data.font}`;
      let m = pillCache.get(c);
      if (!m || m.key !== key) {
        m = { key, w1: ctx.measureText(pp.shape).width, w2: ctx.measureText(pp.rest).width };
        pillCache.set(c, m);
      }
      const leftEnd = bx + 4 + ctx.measureText(text).width;
      const xr = x + cw - 8;
      const x2 = xr - m.w2;
      const x1 = x2 - m.w1;
      if (x1 >= leftEnd + 8) {
        const y = top + (stripH - 2) / 2;
        ctx.fillStyle = colors.text;
        ctx.fillText(pp.shape, x1, y);
        ctx.fillStyle = colors.accent;
        ctx.fillText(pp.rest, x2, y);
        ctx.fillRect(x2 + ctx.measureText(" · ").width, top + stripH - 5, m.w2 - ctx.measureText(" · ").width, 1);
        pillRects.set(c, [x1, x2, xr]);
      }
    }
    ctx.font = headerFont;
    ctx.restore();
  }

  function drawTick(ctx: CanvasRenderingContext2D, x: number, y: number, cw: number, on: boolean): void {
    const size = Math.min(14, geom.tickRoom, cw - 6);
    if (size < 6) return;
    const bx = Math.round(x + (cw - size) / 2) + 0.5;
    const by = Math.round(y + (lineH - size) / 2) + 0.5;
    ctx.lineWidth = 1.5;
    ctx.strokeStyle = on ? colors.accent : colors.muted;
    if (on) {
      ctx.fillStyle = colors.accent;
      ctx.fillRect(bx, by, size, size);
      ctx.strokeStyle = "#fff";
      ctx.beginPath();
      ctx.moveTo(bx + size * 0.22, by + size * 0.52);
      ctx.lineTo(bx + size * 0.42, by + size * 0.72);
      ctx.lineTo(bx + size * 0.78, by + size * 0.3);
      ctx.stroke();
    } else {
      ctx.strokeRect(bx, by, size, size);
    }
    ctx.lineWidth = 1;
  }

  /** A small padlock (protected column), its left edge at `x`, centred on `cy`. */
  function drawLock(ctx: CanvasRenderingContext2D, x: number, cy: number): void {
    ctx.save();
    ctx.strokeStyle = colors.accent;
    ctx.fillStyle = colors.accent;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.arc(x + 4.5, cy - 1.5, 3, Math.PI, 0);
    ctx.stroke();
    ctx.fillRect(x, cy - 1.5, 9, 6.5);
    ctx.restore();
  }

  function drawCells(
    ctx: CanvasRenderingContext2D,
    rs: Span,
    cs: Span,
    sel: { row: number; col: number; rows: number; cols: number },
    active: Cell,
    extras: Rect[],
  ): void {
    const pad = Math.round(fontPx * 0.45);
    // Widths and value types are kept between frames (scrolling draws the
    // same texts again); the width cache starts over when the font changes.
    if (widthFont !== ctx.font || widthCache.size > 50_000) {
      widthCache.clear();
      widthFont = ctx.font;
    }
    if (typeCache.size > 50_000) typeCache.clear();
    const measure = (s: string) => {
      let w = widthCache.get(s);
      if (w === undefined) {
        w = ctx.measureText(s).width;
        widthCache.set(s, w);
      }
      return w;
    };
    const typed = tab.info.typed;
    const typeOf = (s: string, c: number) => {
      // A column the person typed is not guessed.
      const ty = typed && typed.length ? columnTypeOf(typed, c) : "auto";
      if (ty !== "auto") return valueTypeFor(s, ty);
      let k = typeCache.get(s);
      if (k === undefined) {
        k = valueType(s);
        typeCache.set(s, k);
      }
      return k;
    };
    const lines = Math.max(1, Math.min(MAX_ROW_LINES, tab.rowLines));
    // Rows on screen with a group line under them (the divider column's
    // value changes on the next row).
    const under = new Set<number>();
    const dc = tab.divider;
    if (dc !== null) {
      for (let r = Math.max(rs.start, tab.firstRow); r < rs.end; r++) {
        const a = tab.cache.get(r, dc);
        const b = tab.cache.get(r + 1, dc);
        if (a !== undefined && b !== undefined && r + 1 < tab.info.rows && a !== b) under.add(r);
      }
    }
    const typeColour = { number: "#2f6fd0", date: "#2e8b57" } as const;
    // Custom codes' colours ([Red] ...): the readable shade for this grid, none in high contrast.
    const darkGrid = isDarkColor(colors.surface);
    const forcedColors = forced.matches;
    // Problem cells: a red fill, a wavy underline or both (View > Show problems as).
    const problemStyle = prefs.data.problemStyle;
    const underline = problemStyle !== "fill" && tab.problems.size > 0;
    let firstShown = -1;
    if (underline) {
      for (let c = 0; c < tab.info.cols; c++) {
        if (tab.columns.width(c) !== 0) {
          firstShown = c;
          break;
        }
      }
    }
    const ghostsOn = tab.ghosts.size > 0 && prefs.data.showGhosts;
    const diffOn = tab.diffOn && tab.diffMarks.size > 0;
    // (Read once: reactive state is not read for every cell.)
    const dateCol = tab.dateMarks.size ? (tab.dateCheck?.col ?? -1) : -1;
    const fillOn = tab.fillMarked > 0 && tab.fillMarks.size > 0;
    // Long text that spills into the empty cells to its right, drawn after
    // every column (so the next cells' backgrounds don't cover it).
    const spills: { text: string; x: number; y: number; to: number; h: number; colour: string }[] = [];
    // X-ray: cells and columns with a gremlin on this screen.
    const xray = prefs.data.xray;
    let xrayCells = 0;
    const xrayCols = new Set<number>();
    let x = cs.pos;
    for (let c = cs.start; c < cs.end; c++) {
      const cw = tab.columns.width(c);
      if (cw === 0) continue;
      const fmt = tab.columns.formats.get(c);
      // Time, date and time and custom codes: the compiled display, looked up once for the column.
      const codedCol = !!fmt && (fmt.kind === "custom" || fmt.kind === "time" || fmt.kind === "datetime");
      const display = codedCol ? displayFor(fmt) : null;
      const dayFirst = !!fmt && dayFirstCol(tab.info.typed, c);
      const scale = tab.scales.length ? tab.scales.find((s) => s.col === c) : undefined;
      const range = scale ? tab.ranges.get(c) : undefined;
      const wrapCol = tab.columns.wraps.has(c);
      const align = tab.columns.aligns.get(c);
      const clipText = tab.columns.clips.has(c);
      let y = rs.pos;
      // The wavy lines of this column, drawn as one path.
      let wave: Path2D | null = null;
      ctx.save();
      ctx.beginPath();
      ctx.rect(x, rs.pos, cw, geom.between(rs.start, rs.end));
      ctx.clip();
      for (let r = rs.start; r < rs.end; r++, y += geom.h(r - 1)) {
        const rh = geom.h(r);
        const rl = geom.lines(r, lines);
        const wrap = wrapCol && rl > 1;
        if (tab.banded && (r - tab.firstRow) % 2 === 1) {
          ctx.fillStyle = colors.accent;
          ctx.globalAlpha = 0.08;
          ctx.fillRect(x, y, cw, rh);
          ctx.globalAlpha = 1;
        }
        if ((contains(sel, r, c) || (extras.length > 0 && containsAny(extras, r, c))) && !(r === active.row && c === active.col)) {
          ctx.fillStyle = colors.accent;
          ctx.globalAlpha = 0.12;
          ctx.fillRect(x, y, cw, rh);
          ctx.globalAlpha = 1;
        }
        if (tab.findHits.size && tab.findHits.has(`${r}:${c}`)) {
          // Every match of the find bar's search, lit up.
          ctx.fillStyle = FIND_COLOR;
          ctx.globalAlpha = 0.35;
          ctx.fillRect(x, y, cw, rh);
          ctx.globalAlpha = 1;
        }
        if (tab.picked.size && tab.picked.has(`${r}:${c}`)) {
          // Cells Go To Special picked.
          ctx.fillStyle = colors.accent;
          ctx.globalAlpha = 0.3;
          ctx.fillRect(x, y, cw, rh);
          ctx.globalAlpha = 1;
          ctx.strokeStyle = colors.accent;
          ctx.strokeRect(x + 1.5, y + 1.5, cw - 3, rh - 3);
        }
        const mark = tab.marks.size ? (tab.marks.get(`${r}:${c}`) ?? tab.marks.get(`${r}:*`)) : undefined;
        if (underline && (tab.problems.has(`${r}:${c}`) || (c === firstShown && tab.problems.has(`${r}:*`)))) {
          const wy = y + rh - 3;
          const end = x + Math.min(cw, 600) - 2;
          wave ??= new Path2D();
          wave.moveTo(x + 2, wy);
          for (let wx = x + 2; wx < end; wx += 4) {
            wave.lineTo(wx + 2, wy - 2);
            wave.lineTo(wx + 4, wy);
          }
        }
        if (mark !== undefined && !(mark === PROBLEM && problemStyle === "underline")) {
          ctx.fillStyle = mark === PROBLEM ? PROBLEM_COLOR : (PALETTE[mark]?.color ?? colors.accent);
          ctx.globalAlpha = 0.28;
          ctx.fillRect(x, y, cw, rh);
          ctx.globalAlpha = 1;
        }
        if (tab.showEdits && tab.edits.has(`${r}:${c}`)) {
          // My edits: a small triangle in the top right corner.
          const k = Math.min(8, rh / 2);
          ctx.fillStyle = EDIT_COLOR;
          ctx.beginPath();
          ctx.moveTo(x + cw - k, y);
          ctx.lineTo(x + cw, y);
          ctx.lineTo(x + cw, y + k);
          ctx.closePath();
          ctx.fill();
        }
        const t = tab.cache.get(r, c);
        let filled = false;
        if (scale && range && t !== undefined && !(tab.header && r === 0)) {
          const v = readNumberFor(tab.info.typed, c, t);
          if (v !== null) {
            if (scale.kind === "bar") {
              const b = barSpan(v, range[0], range[1]);
              ctx.fillStyle = v < 0 ? PROBLEM_COLOR : colors.accent;
              ctx.globalAlpha = 0.35;
              ctx.fillRect(x + 2 + b.from * (cw - 4), y + 3, Math.max(1, (b.to - b.from) * (cw - 4)), rh - 6);
              ctx.globalAlpha = 1;
            } else {
              ctx.fillStyle = scaleColour(scale.kind, scalePos(v, range[0], range[1]));
              ctx.fillRect(x, y, cw, rh);
              filled = true;
            }
          }
        }
        const tick = t !== undefined && fmt?.kind === "checkbox" && !(tab.header && r === 0) ? tickOf(t) : null;
        if (t === undefined) {
          ctx.fillStyle = colors.border;
          ctx.fillRect(x + pad, y + rh / 2 - 1, Math.min(24, cw - 2 * pad), 2);
        } else if (tick !== null) {
          drawTick(ctx, x, y, cw, tick);
        } else if (t !== "") {
          const header = tab.header && r === 0;
          const invisible = (prefs.data.showInvisible || xray) && !header;
          // Time, date and time and custom codes: shown when the code reads the cell (the same text counts too).
          const coded = codedCol && !header;
          const painted = coded && !invisible ? (display?.render(t, dayFirst) ?? null) : null;
          const shown = painted ? painted.text : invisible ? t : fmt && !header && !coded ? formatCell(t, fmt, dayFirst) : t;
          const formatted = coded ? painted !== null : !!fmt && shown !== t;
          const codeColor = painted ? codeColorCss(painted.color, darkGrid, forcedColors) : null;
          const link = !fmt && !header && /[.@:]/.test(t) ? linkOf(t) : null;
          const kind = tab.valueTypes && !header && !link ? typeOf(t, c) : "text";
          // Text on a colour-scale fill is always dark, so it reads on every shade.
          ctx.fillStyle = filled ? "#111" : codeColor ? codeColor : link ? colors.accent : kind === "number" || kind === "date" ? typeColour[kind] : colors.text;
          const cut = tab.cache.isTruncated(r, c);
          // Where the text lines up: the column's choice, or numbers and
          // dates on the right (as in Excel) and the rest on the left.
          // A formatted value (number, percent, currency or date) counts as
          // what it was formatted as.
          const auto = !header && !link && prefs.data.alignNumbers && (fmt ? formatted && fmt.kind !== "checkbox" : typeOf(t, c) !== "text");
          const side = align ?? (auto || (fmt && formatted && fmt.kind !== "date" && fmt.kind !== "time" && fmt.kind !== "datetime" && !header) ? "right" : "left");
          const at = (w: number): number =>
            side === "right" ? Math.max(x + pad, x + cw - pad - w) : side === "center" ? Math.max(x + pad, x + (cw - w) / 2) : x + pad;
          if (invisible && !filled) {
            // Show invisible characters: faint marks for spaces, tabs and
            // line breaks; odd spaces in the warning colour. Clipped to the
            // cell (no spilling), so every mark belongs to this cell.
            const runs = xray ? xrayRuns(shown) : invisibleRuns(shown);
            if (xray && runs.some((r) => r.glow)) {
              xrayCells++;
              xrayCols.add(c);
            }
            let text = runs.map((r) => r.text).join("");
            if (cut) text += "…";
            let tx = at(measure(text));
            const ty = y + rh / 2 + 0.5;
            const plain = ctx.fillStyle;
            for (const run of runs) {
              const w = measure(run.text);
              if (run.kind === "odd") {
                ctx.fillStyle = ODD_COLOR;
                ctx.globalAlpha = 0.25;
                ctx.fillRect(tx, y + 3, w, rh - 6);
                ctx.globalAlpha = 1;
              }
              if (run.glow) {
                // A gremlin: a bright outline round it.
                ctx.save();
                ctx.strokeStyle = GLOW_COLOR;
                ctx.shadowColor = GLOW_COLOR;
                ctx.shadowBlur = 6;
                ctx.lineWidth = 1.5;
                ctx.strokeRect(tx + 0.5, y + 3.5, Math.max(4, w - 1), rh - 7);
                ctx.restore();
              }
              ctx.fillStyle = run.kind === "odd" ? ODD_COLOR : run.kind === "mark" ? colors.muted : plain;
              ctx.fillText(run.text, tx, ty);
              tx += w;
              if (tx > x + cw) break;
            }
            ctx.fillStyle = plain;
            if (cut) ctx.fillText("…", tx, ty);
          } else if (wrap) {
            const out = wrapLines(shown, Math.max(8, cw - 2 * pad), measure, rl);
            if (cut && out.length) out[out.length - 1] += "…";
            // The block of lines sits in the middle of the row, as one-line text does.
            const top = y + rh / 2 + 0.5 - ((out.length - 1) * textLineH) / 2;
            out.forEach((line, i) => ctx.fillText(line, at(measure(line)), top + i * textLineH));
          } else {
            let text = displayText(shown);
            if (cut) text += "…";
            const w = measure(text);
            const tx = at(w);
            const ty = y + rh / 2 + 0.5;
            // Too long for its cell: left-aligned text spills into the empty
            // cells to its right, as in Excel (unless the column clips).
            let to = x + cw;
            if (side === "left" && !clipText && !filled && w > cw - 2 * pad) {
              for (let k = c + 1; k < cs.end && to < tx + w + pad; k++) {
                const kw = tab.columns.width(k);
                if (kw === 0) continue;
                if (tab.cache.get(r, k) !== "") break;
                to += kw;
              }
            }
            if (to > x + cw) spills.push({ text, x: tx, y: ty, to, h: rh, colour: ctx.fillStyle as string });
            else ctx.fillText(text, tx, ty);
            if (link) ctx.fillRect(tx, ty + Math.round(fontPx * 0.55), Math.min(w, cw - 2 * pad), 1);
          }
        }
        if (dateCol === c && tab.dateMarks.has(r)) {
          // Amber, with a corner triangle so the mark does not rest on colour.
          ctx.fillStyle = DATE_AMBER;
          ctx.globalAlpha = 0.28;
          ctx.fillRect(x, y, cw - 1, rh - 1);
          ctx.globalAlpha = 1;
          const side = Math.min(8, rh - 2);
          ctx.beginPath();
          ctx.moveTo(x + cw - 1 - side, y);
          ctx.lineTo(x + cw - 1, y);
          ctx.lineTo(x + cw - 1, y + side);
          ctx.closePath();
          ctx.fill();
        }
        if (fillOn && tab.fillMarks.has(`${r}:${c}`)) {
          // Left blank by the fill's stops: amber, with a dashed edge so the mark does not rest on colour.
          ctx.fillStyle = DATE_AMBER;
          ctx.globalAlpha = 0.22;
          ctx.fillRect(x, y, cw - 1, rh - 1);
          ctx.globalAlpha = 1;
          ctx.strokeStyle = DATE_AMBER;
          ctx.setLineDash([3, 2]);
          ctx.strokeRect(x + 1.5, y + 1.5, cw - 4, rh - 4);
          ctx.setLineDash([]);
        }
        if (diffOn) {
          const dk = tab.diffMarks.get(`${r}:${c}`) ?? tab.diffMarks.get(`${r}:*`);
          if (dk !== undefined) {
            ctx.fillStyle = DIFF_COLORS[dk] ?? DIFF_COLORS[0]!;
            ctx.globalAlpha = dk === 0 ? 0.4 : 0.22;
            ctx.fillRect(x, y, cw - 1, rh - 1);
            ctx.globalAlpha = 1;
          }
        }
        const ghost = ghostsOn ? ghostAt(r, c) : undefined;
        if (ghost) {
          // What Replace all would make of this cell: on a tall row the old text is struck out above the
          // new text; on a one-line row the new text takes the cell's place on a green tint (the tooltip has both).
          const gt = tab.cache.get(r, c) ?? "";
          const lineY = y + rh / 2 + 0.5;
          ctx.fillStyle = colors.bg;
          ctx.fillRect(x, y, cw - 1, rh - 1);
          ctx.fillStyle = GHOST_COLOR;
          ctx.globalAlpha = 0.16;
          ctx.fillRect(x, y, cw - 1, rh - 1);
          ctx.globalAlpha = 1;
          const fit = (s: string): string => {
            let text = displayText(s);
            if (measure(text) <= cw - 2 * pad) return text;
            while (text.length > 1 && measure(text + "…") > cw - 2 * pad) text = text.slice(0, -1);
            return text + "…";
          };
          if (rl > 1 && rh >= 2 * textLineH) {
            const oldLine = fit(gt);
            const oy = y + textLineH / 2 + 2;
            ctx.fillStyle = colors.muted;
            ctx.fillText(oldLine, x + pad, oy);
            ctx.fillRect(x + pad, oy, Math.min(measure(oldLine), cw - 2 * pad), 1);
            ctx.fillStyle = GHOST_COLOR;
            ctx.fillText(fit(ghost.after), x + pad, oy + textLineH);
          } else {
            ctx.fillStyle = GHOST_COLOR;
            ctx.fillText(fit(ghost.after), x + pad, lineY);
          }
        }
        if (prefs.data.gridLines) {
          ctx.fillStyle = colors.border;
          ctx.fillRect(x, y + rh - 1, cw, 1);
        }
        if (under.has(r)) {
          ctx.fillStyle = colors.accent;
          ctx.fillRect(x, y + rh - 2, cw, 2);
        }
      }
      if (wave) {
        ctx.strokeStyle = PROBLEM_COLOR;
        ctx.lineWidth = 1.3;
        ctx.stroke(wave);
      }
      ctx.restore();
      if (prefs.data.gridLines) {
        ctx.fillStyle = colors.border;
        ctx.fillRect(x + cw - 1, rs.pos, 1, geom.between(rs.start, rs.end));
      }
      x += cw;
    }
    // View › List arrows on every cell: a quiet arrow on each cell of a
    // column with a list of allowed values.
    if (prefs.data.listArrows && !readOnly && listCols.size) {
      for (let c = cs.start; c < cs.end; c++) {
        const cw = tab.columns.width(c);
        if (!listCols.has(c) || cw <= PICK_BTN + 8) continue;
        const cx = cs.pos + tab.columns.x(c) - tab.columns.x(cs.start) + cw - PICK_BTN / 2 - 2;
        ctx.fillStyle = colors.muted;
        for (let r = rs.start; r < rs.end; r++) {
          if ((tab.header && r === 0) || (r === active.row && c === active.col)) continue;
          const cy = rs.pos + geom.top(r) - geom.top(rs.start) + lineH / 2;
          ctx.beginPath();
          ctx.moveTo(cx - 3, cy - 1.5);
          ctx.lineTo(cx + 3, cy - 1.5);
          ctx.lineTo(cx, cy + 2);
          ctx.closePath();
          ctx.fill();
        }
      }
    }
    if (xray || lastXray.cells !== 0) {
      if (lastXray.cells !== xrayCells || lastXray.cols !== xrayCols.size) {
        lastXray = { cells: xrayCells, cols: xrayCols.size };
        onXray?.(xrayCells, xrayCols.size);
      }
    }
    for (const sp of spills) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(sp.x, sp.y - sp.h / 2, sp.to - sp.x - 1, sp.h);
      ctx.clip();
      ctx.fillStyle = sp.colour;
      ctx.fillText(sp.text, sp.x, sp.y);
      ctx.restore();
    }
    // Active cell outline.
    if (active.row >= rs.start && active.row < rs.end && active.col >= cs.start && active.col < cs.end) {
      const ax = cs.pos + tab.columns.x(active.col) - tab.columns.x(cs.start);
      const ay = rs.pos + geom.top(active.row) - geom.top(rs.start);
      const ah = geom.h(active.row);
      const aw = tab.columns.width(active.col);
      ctx.strokeStyle = colors.accent;
      ctx.lineWidth = 2;
      ctx.strokeRect(ax + 1, ay + 1, aw - 2, ah - 2);
      ctx.lineWidth = 1;
      // A pick-list arrow on cells of a column with a list of allowed values.
      if (listCols.has(active.col) && !readOnly && !(tab.header && active.row === 0) && aw > PICK_BTN + 8) {
        const bx = ax + aw - PICK_BTN - 2;
        ctx.fillStyle = colors.surface;
        ctx.fillRect(bx, ay + 3, PICK_BTN, Math.min(lineH, ah) - 6);
        ctx.fillStyle = colors.accent;
        ctx.beginPath();
        const cx = bx + PICK_BTN / 2;
        const cy = ay + lineH / 2;
        ctx.moveTo(cx - 4, cy - 2);
        ctx.lineTo(cx + 4, cy - 2);
        ctx.lineTo(cx, cy + 3);
        ctx.closePath();
        ctx.fill();
      }
    }
  }

  /** Width of the filter button drawn at the right of a column header. */
  const FILTER_BTN = 16;
  const CORNER_BTN_X = 4;
  const filtered = $derived(new Set(tab.info.filter_cols ?? []));

  /** A small arrow button; a funnel when the column has a filter rule. */
  function drawHeadArrow(ctx: CanvasRenderingContext2D, x: number): void {
    const h = Math.min(FILTER_BTN, lineH - 6);
    const y = (lineH - h) / 2;
    ctx.fillStyle = colors.surface;
    ctx.fillRect(x, y, FILTER_BTN, h);
    ctx.fillStyle = colors.muted;
    const cx = x + FILTER_BTN / 2;
    const cy = lineH / 2;
    ctx.beginPath();
    ctx.moveTo(cx - 4, cy - 2);
    ctx.lineTo(cx + 4, cy - 2);
    ctx.lineTo(cx, cy + 3);
    ctx.closePath();
    ctx.fill();
  }

  function drawFilterButton(ctx: CanvasRenderingContext2D, x: number, on: boolean): void {
    const h = Math.min(FILTER_BTN, lineH - 6);
    const y = (lineH - h) / 2;
    ctx.fillStyle = on ? colors.accent : colors.surface;
    ctx.globalAlpha = on ? 0.9 : 1;
    ctx.fillRect(x, y, FILTER_BTN, h);
    ctx.globalAlpha = 1;
    ctx.strokeStyle = colors.border;
    ctx.strokeRect(x + 0.5, y + 0.5, FILTER_BTN - 1, h - 1);
    ctx.fillStyle = on ? "#fff" : colors.muted;
    ctx.beginPath();
    const cx = x + FILTER_BTN / 2;
    const cy = lineH / 2;
    if (on) {
      // Funnel.
      ctx.moveTo(cx - 5, cy - 4);
      ctx.lineTo(cx + 5, cy - 4);
      ctx.lineTo(cx + 1, cy);
      ctx.lineTo(cx + 1, cy + 4);
      ctx.lineTo(cx - 1, cy + 5);
      ctx.lineTo(cx - 1, cy);
    } else {
      ctx.moveTo(cx - 4, cy - 2);
      ctx.lineTo(cx + 4, cy - 2);
      ctx.lineTo(cx, cy + 3);
    }
    ctx.closePath();
    ctx.fill();
  }

  /** File rows hidden between shown row `r - 1` and shown row `r` (`r` = the row count: after the last one). */
  function gapAbove(r: number): number {
    if (!tab.info.filtered) return 0;
    const before = r === 0 ? -1 : tab.cache.rowNumber(r - 1);
    const place = r >= tab.info.rows ? tab.info.total_rows : tab.cache.rowNumber(r);
    return gapBetween(before, place);
  }

  function seamLine(ctx: CanvasRenderingContext2D, y: number): void {
    ctx.save();
    // The text colour, not the accent: the row numbers beside it are in the accent while rows are hidden, and an
    // amber accent would look like the date marks.
    ctx.strokeStyle = colors.text;
    ctx.lineWidth = 2;
    ctx.setLineDash([2, 3]);
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(rowHeaderW - 1, y);
    ctx.stroke();
    ctx.restore();
  }

  /** The seam within 4 pixels of `py` in the row numbers: the shown row below it and the rows hidden there. */
  function seamAt(py: number, r: number): { row: number; count: number } | null {
    if (!tab.info.filtered || r < 0) return null;
    const rows = visibleRows();
    const top = rowY(r, rows);
    const row = Math.abs(py - top) <= 4 ? r : Math.abs(py - (top + geom.h(r))) <= 4 ? r + 1 : -1;
    // Between two rows, or past the last one.
    if (row < 0) return null;
    const count = gapAbove(row);
    return count ? { row, count } : null;
  }

  /** The rows hidden by hand in the gap being pointed at, asked once per gap and state of the table. */
  let gapTip: { key: string; byHand?: number } | null = null;
  function gapByHand(row: number): number | undefined {
    if (!tab.info.hidden_rows) return 0;
    const key = `${tab.id}:${row}:${tab.info.rows}:${tab.info.data_revision}:${tab.version}`;
    if (gapTip?.key === key) return gapTip.byHand;
    const asked: { key: string; byHand?: number } = { key };
    gapTip = asked;
    void backend()
      .gapHidden(tab.id, row)
      .then((byHand) => {
        asked.byHand = byHand;
        const count = gapAbove(row);
        if (gapTip === asked && count) tip = seamWords(count, byHand);
      })
      .catch(() => {});
    return undefined;
  }

  /** The number shown for row `r`: its place in the whole file. */
  function rowLabel(r: number): string {
    if (!tab.info.filtered) return String(r + 1);
    const n = tab.cache.rowNumber(r);
    return n === undefined ? "" : String(n + 1);
  }

  // ---- hit testing ---------------------------------------------------------
  type Hit =
    | { area: "cell"; row: number; col: number }
    | { area: "col"; col: number; edge: number | null; strip?: boolean }
    | { area: "row"; row: number; edge?: number }
    | { area: "corner" }
    | { area: "none" };

  function hit(px: number, py: number): Hit {
    const rows = visibleRows();
    const cols = visibleCols();
    let col = -1;
    if (px >= rowHeaderW) {
      const inFrozen = px < bodyLeft();
      const base = inFrozen ? 0 : tab.columns.x(frozenCols()) + view.scrollX;
      const rel = inFrozen ? px - rowHeaderW : px - bodyLeft();
      col = tab.columns.at(base + rel);
      if (!inFrozen && col < frozenCols()) col = frozenCols();
    }
    let row = -1;
    if (py >= headH) {
      row = py < bodyTop() ? geom.rowAt(geom.top(rows.frozen.start) + (py - headH)) : geom.rowAt(geom.top(rows.body.start) + (py - rows.body.pos));
      if (row >= tab.info.rows) row = tab.info.rows - 1;
    }
    if (py < headH && px < rowHeaderW) return { area: "corner" };
    if (py < headH && col >= 0) {
      // Near a column's right edge: resize handle.
      let edge: number | null = null;
      const right = colX(col, cols) + tab.columns.width(col);
      const prevRight = colX(col, cols);
      if (Math.abs(px - right) <= 4) edge = col;
      else if (Math.abs(px - prevRight) <= 4 && col > 0) edge = tab.columns.step(col, -1);
      return { area: "col", col, edge, strip: stripH > 0 && py >= lineH && edge === null };
    }
    if (px < rowHeaderW && row >= 0) {
      // Near the bottom edge of a row number: the row's height can be dragged
      // (with rows hidden too, but a seam over hidden rows keeps its place, and
      // so does the freeze line).
      let edge: number | undefined;
      if (!onFreezeEdge(px, py) && !seamAt(py, row)) {
        const y0 = rowY(row, rows);
        if (py >= y0 + geom.h(row) - 4) edge = row;
        else if (py < y0 + 3 && row > tab.firstRow) edge = row - 1;
      }
      return edge === undefined ? { area: "row", row } : { area: "row", row, edge };
    }
    if (row >= 0 && col >= 0) return { area: "cell", row, col };
    return { area: "none" };
  }

  // ---- selection and navigation ----------------------------------------------
  function lastRow(): number {
    return Math.max(tab.firstRow, tab.info.rows - 1);
  }

  /** Select from `anchor` to `focus`; `scroll` brings the focus into view
   *  (off for whole rows/columns, which keep the view where it is).
   *  `active`: the active cell when it is not the anchor (kept only while
   *  inside the block). */
  export function select(anchor: Cell, focus: Cell = anchor, scroll = true, active?: Cell, keep = false): void {
    const clamp = (c: Cell): Cell => ({
      row: Math.min(Math.max(tab.firstRow, c.row), lastRow()),
      col: Math.min(Math.max(0, c.col), Math.max(0, tab.info.cols - 1)),
    });
    if (!advancing) tabStartCol = null;
    const sel: Selection = { anchor: clamp(anchor), focus: clamp(focus) };
    if (active) {
      const a = clamp(active);
      if ((a.row !== sel.anchor.row || a.col !== sel.anchor.col) && contains(rectOf(sel), a.row, a.col)) sel.active = a;
    }
    // `keep`: move the last block only and leave the earlier ones (Shift+click, Shift+arrows).
    if (keep) tab.setPrimary(sel);
    else tab.sel = sel;
    if (scroll) scrollIntoView(tab.sel.focus);
    else redraw();
  }

  /** (Ctrl+click adds blocks only while the grid can be selected in.) */
  const readOnlyAreas = (): boolean => tab.info.rows === 0;

  /** Ctrl+click and Ctrl+drag: add a block, the last one picked. */
  function addBlock(anchor: Cell, focus: Cell = anchor): void {
    const clamp = (c: Cell): Cell => ({
      row: Math.min(Math.max(tab.firstRow, c.row), lastRow()),
      col: Math.min(Math.max(0, c.col), Math.max(0, tab.info.cols - 1)),
    });
    if (!tab.addArea({ anchor: clamp(anchor), focus: clamp(focus) })) onMessage(`That is as many blocks as one selection holds (${MAX_AREAS.toLocaleString()}). Click once to start a new selection.`);
    redraw();
  }

  /** Arrow keys: a plain move starts from the active cell (and leaves the
   *  block); with Shift the far corner moves, the active cell stays. */
  export function move(dr: number, dc: number, extend: boolean): void {
    const f = extend ? tab.sel.focus : tab.cell;
    const col = dc === 0 ? f.col : tab.columns.step(f.col, dc > 0 ? 1 : -1, Math.abs(dc));
    const next = { row: f.row + dr, col };
    if (extend) select(tab.sel.anchor, next, true, tab.sel.active, tab.extra.length > 0);
    else select(next);
  }

  /** Enter (down, or up with Shift) and Tab (right, or left with Shift),
   *  as in Excel and Google Sheets: inside a selected block the active cell
   *  moves through the block (Enter down each column, Tab along each row,
   *  wrapping round) and the block stays; otherwise Tab moves right and
   *  remembers where the run of Tabs started, and Enter goes down, back to
   *  that column. */
  export function advance(dr: number, dc: number): void {
    // Enter set to stay put (Options): nothing moves.
    if (dr === 0 && dc === 0) return;
    const r = tab.drawRect;
    const a = tab.cell;
    advancing = true;
    try {
      // Several blocks: through each in the order they were picked, then the next block.
      if (tab.extra.length > 0) {
        const go = stepAcrossBlocks(tab.areas, a, dr, dc, (c) => tab.columns.isHidden(c));
        if (!go) return;
        tab.setBlocks(go.blocks, go.cell);
        scrollIntoView(go.cell);
        redraw();
        return;
      }
      if (r.rows * r.cols > 1) {
        // Hidden columns are passed over (up to a thousand in a row); if
        // the block shows no column at all, nothing moves.
        const go = stepInBlock(r, a, dr, dc, (c) => tab.columns.isHidden(c));
        if (!go) return;
        select(tab.sel.anchor, tab.sel.focus, false, go.cell);
        scrollIntoView(go.cell);
        return;
      }
      if (dc !== 0) {
        if (tabStartCol === null) tabStartCol = a.col;
        move(0, dc, false);
        return;
      }
      const back = dr > 0 ? tabStartCol : null;
      tabStartCol = null;
      if (back !== null && !tab.columns.isHidden(back)) select({ row: a.row + 1, col: back });
      else move(dr, 0, false);
    } finally {
      advancing = false;
    }
  }

  export function pageRows(): number {
    const f = tab.firstRow + frozenRows();
    return Math.max(1, geom.rowAt(geom.top(f) + (viewH() - bodyTop())) - f - 1);
  }

  /** How many visible columns fit on screen (Alt+PgDn moves this far). */
  export function pageCols(): number {
    const cols = visibleCols();
    let n = 0;
    for (let c = cols.body.start; c < cols.body.end; c++) if (tab.columns.width(c) > 0) n++;
    return Math.max(1, n - 1);
  }

  /** Where a cell is on screen (its bottom-left corner), for a menu opened
   *  from the keyboard; the top-left of the grid when it is off screen. */
  export function cellPoint(c: Cell): { x: number; y: number } {
    const b = canvas.getBoundingClientRect();
    const r = cellRect(c);
    return r ? { x: b.left + r.x + 4, y: b.top + r.y + r.h } : { x: b.left + rowHeaderW, y: b.top + headH };
  }

  /** Space on a tick box ticks or unticks it. Returns false when the
   *  active cell is not a tick box. */
  export async function toggleActiveTick(): Promise<boolean> {
    const { row, col } = tab.cell;
    if (readOnly || locked || tab.columns.formats.get(col)?.kind !== "checkbox" || (tab.header && row === 0)) return false;
    const t = tab.cache.get(row, col);
    if (t === undefined || tickOf(t) === null) return false;
    await toggleTick(row, col);
    return true;
  }

  /** Set while a mouse press, drag or release in the grid runs: a reveal then
   *  moves the view only by the hidden part, so the cell stays under the pointer. */
  let pointerReveal = false;

  /** Bring a cell into view. Scrolling forward stops on a whole row and column
   *  (`snap`, as spreadsheets do), except for a reveal from the mouse. */
  export function scrollIntoView(c: Cell, snap = !pointerReveal): void {
    const fr = frozenRows();
    const off = tab.firstRow;
    if (c.row >= off + fr) {
      const y = geom.top(c.row) - geom.top(off + fr);
      const rh = geom.h(c.row);
      const vis = Math.max(rh, rowsVis());
      if (y < view.scrollY) view.scrollY = y;
      else if (y + rh > view.scrollY + vis) view.scrollY = snap ? snapForward(rowAxis, off + fr, c.row, rh, vis) : y + rh - vis;
    }
    if (c.col >= frozenCols()) {
      const x = tab.columns.x(c.col) - tab.columns.x(frozenCols());
      const vis = viewW() - bodyLeft();
      const cw = tab.columns.width(c.col);
      if (x < view.scrollX) view.scrollX = x;
      else if (x + cw > view.scrollX + vis) view.scrollX = snap ? snapForward(colAxis, frozenCols(), c.col, cw, vis) : Math.min(x, x + cw - vis);
    }
    clampScroll();
    redraw();
  }

  /** Fit a column to the widest value currently loaded on screen. */
  export function autoFit(col: number): void {
    void fitCols(col, 1);
  }

  /** Rows read at the top and at the bottom of the file when fitting, so a
   *  long value off screen is measured too (Excel measures every row; this
   *  is close enough at any size). */
  const FIT_SAMPLE_ROWS = 2_000;

  function fitOne(col: number, value: (row: number) => string | undefined, more: string[] = []): void {
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.font = headerFont;
    let best = ctx.measureText(colTitle(col)).width;
    ctx.font = font;
    const rows = visibleRows();
    for (let r = rows.body.start; r < rows.body.end; r++) {
      const t = value(r);
      if (t) best = Math.max(best, ctx.measureText(displayText(t).slice(0, 200)).width);
    }
    // The longest few of the sampled values (measuring is the slow part).
    const longest = more.filter(Boolean).sort((a, b) => b.length - a.length).slice(0, 50);
    for (const t of longest) best = Math.max(best, ctx.measureText(displayText(t).slice(0, 200)).width);
    tab.columns.setWidth(col, Math.min(600, Math.max(40, Math.ceil(best) + 2 * Math.round(fontPx * 0.45) + 4)));
  }

  /** Fit the shown columns of from..from+count to the rows on screen, up to
   *  MAX_FIT_COLS of them. Columns scrolled out of view are read for those
   *  rows first (one read), so they fit their text, not just the heading. */
  export async function fitCols(from: number, count: number): Promise<void> {
    // The reads below wait: if another file's tab is shown meanwhile, stop.
    const fitTab = tab;
    const cols: number[] = [];
    let shown = 0;
    for (let c = from; c < Math.min(from + count, tab.info.cols); c++) {
      if (tab.columns.isHidden(c)) continue;
      shown++;
      if (cols.length < MAX_FIT_COLS) cols.push(c);
    }
    if (!cols.length) return;
    const rows = visibleRows();
    const r0 = rows.body.start;
    const n = rows.body.end - r0;
    const missing = cols.filter((c) => {
      for (let r = r0; r < r0 + n; r++) if (tab.cache.get(r, c) === undefined) return true;
      return false;
    });
    // Read the missing columns in bands the engine accepts in one read
    // (VIEWPORT_CELLS cells), a few calls at most.
    const reads: ViewportData[] = [];
    if (missing.length && n > 0) {
      const band = Math.max(1, Math.floor(VIEWPORT_CELLS / n));
      let i = 0;
      while (i < missing.length) {
        const lo = missing[i]!;
        let j = i;
        while (j + 1 < missing.length && missing[j + 1]! - lo < band) j++;
        try {
          reads.push(await backend().viewport(tab.id, r0, n, lo, missing[j]! - lo + 1, 200));
        } catch {
          // Fit to what is known.
        }
        i = j + 1;
      }
    }
    // The first and last rows of the file, a band of columns at a time.
    const samples = new Map<number, string[]>(cols.map((c) => [c, []]));
    const first = tab.firstRow;
    const total = tab.info.rows - first;
    if (total > 0) {
      const per = Math.max(50, Math.min(FIT_SAMPLE_ROWS, Math.floor(VIEWPORT_CELLS / cols.length)));
      const spans: [number, number][] = total <= 2 * per ? [[first, total]] : [[first, per], [tab.info.rows - per, per]];
      const lo = cols[0]!;
      const hi = cols[cols.length - 1]!;
      for (const [row, n2] of spans) {
        for (let c0 = lo; c0 <= hi; c0 += Math.max(1, Math.floor(VIEWPORT_CELLS / n2))) {
          const width = Math.min(hi - c0 + 1, Math.max(1, Math.floor(VIEWPORT_CELLS / n2)));
          try {
            const d = await backend().viewport(tab.id, row, n2, c0, width, 200);
            for (const c of cols) {
              if (c < d.firstCol || c >= d.firstCol + d.cols) continue;
              const out = samples.get(c)!;
              for (let i = 0; i < d.rows; i++) out.push(d.cells[i * d.cols + (c - d.firstCol)] ?? "");
            }
          } catch {
            // Fit to what is known.
          }
        }
      }
    }
    if (fitTab !== tab) return;
    for (const c of cols) {
      const d = reads.find((x) => c >= x.firstCol && c < x.firstCol + x.cols);
      fitOne(
        c,
        (r) => {
          const v = tab.cache.get(r, c);
          if (v !== undefined || !d) return v;
          const i = r - d.firstRow;
          return i >= 0 && i < d.rows ? d.cells[i * d.cols + (c - d.firstCol)] : undefined;
        },
        samples.get(c),
      );
    }
    tab.bump();
    if (shown > cols.length) onMessage(`Fitted the first ${MAX_FIT_COLS} of ${shown.toLocaleString()} columns: fitting works on up to ${MAX_FIT_COLS} at once.`);
  }

  /** Make rows tall enough for the wrapped columns' text on screen (1 to
   *  MAX_ROW_LINES lines; every row has the same height). */
  export function fitRowLines(): void {
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.font = font;
    const pad = Math.round(fontPx * 0.45);
    const rows = visibleRows();
    let most = 1;
    for (const c of tab.columns.wraps) {
      const cw = tab.columns.width(c);
      if (cw === 0) continue;
      const fmt = tab.columns.formats.get(c);
      const dayFirst = !!fmt && dayFirstCol(tab.info.typed, c);
      for (let r = rows.body.start; r < rows.body.end && most < MAX_ROW_LINES; r++) {
        const t = tab.cache.get(r, c);
        if (!t) continue;
        const shown = fmt ? formatCell(t, fmt, dayFirst) : t;
        most = Math.max(most, wrapLines(shown, Math.max(8, cw - 2 * pad), (s) => ctx.measureText(s).width, MAX_ROW_LINES).length);
      }
    }
    tab.rowLines = most;
    tab.bump();
  }

  // ---- mouse -----------------------------------------------------------------
  let drag: { kind: "select" | "resize" | "rowresize" | "rows" | "cols" | "fill"; col?: number; startX?: number; startW?: number; row?: number; startY?: number; startH?: number } | null = null;

  function local(e: MouseEvent): [number, number] {
    const r = canvas.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  }

  /** What the last left press in the grid picked: cells, column headings, or something else (row
   *  numbers, the corner, the totals row, a column edge, the scrollbars). The format brush uses it. */
  let lastPick: "cells" | "cols" | "other" = "other";
  export function pickKind(): "cells" | "cols" | "other" {
    return lastPick;
  }

  async function onMouseDown(e: MouseEvent): Promise<void> {
    // The canvas cannot take focus, so the browser's own mousedown handling
    // would move focus to the page body after we focus the text sink, and
    // keys (Ctrl+arrows, typing) would stop reaching the grid. Stop that
    // first, before anything async runs.
    e.preventDefault();
    // The totals row covers the cells under it: a click there is its own. It opens a menu, so the
    // window's "pressed outside the menu" rule must not see this press (and nothing may wait first).
    const [tx, ty] = local(e);
    if (e.button === 0) {
      const h = inTotals(ty) ? null : hit(tx, ty);
      lastPick = h?.area === "cell" ? "cells" : h?.area === "col" && h.edge === null ? "cols" : "other";
    }
    if (inTotals(ty)) {
      e.stopPropagation();
      const at = { x: e.clientX, y: e.clientY };
      if (editing && !(await commitEdit())) return;
      if (e.button === 0) onTotals?.(totalsCol(tx), at.x, at.y);
      return;
    }
    if (editing && !(await commitEdit())) return;
    pointerReveal = true;
    try {
      pressAt(e);
    } finally {
      pointerReveal = false;
    }
  }

  /** The rest of a press, all synchronous (a reveal here does not snap). */
  function pressAt(e: MouseEvent): void {
    sink.focus({ preventScroll: true });
    const [x, y] = local(e);
    const h = hit(x, y);
    const fullCols = Math.max(0, tab.info.cols - 1);
    if (e.button === 2) {
      // Right-click inside the selection keeps it; elsewhere selects the target.
      const r = tab.drawRect;
      if (h.area === "cell" && !contains(r, h.row, h.col)) select({ row: h.row, col: h.col });
      if (h.area === "row" && !(h.row >= r.row && h.row < r.row + r.rows)) select({ row: h.row, col: 0 }, { row: h.row, col: fullCols }, false);
      if (h.area === "col" && !(h.col >= r.col && h.col < r.col + r.cols)) select({ row: tab.firstRow, col: h.col }, { row: lastRow(), col: h.col }, false);
      return;
    }
    if (e.button !== 0) return;
    if (!tab.extra.length && onHandle(x, y) && onFill) {
      if (e.detail === 2) onFillAuto?.();
      else {
        drag = { kind: "fill" };
        fillTo = null;
      }
      return;
    }
    const fz = onFreezeEdge(x, y);
    if (fz) {
      // Frozen rows and columns count from the top-left of the file.
      if (fz === "rows") view.scrollY = 0;
      else view.scrollX = 0;
      clampScroll();
      freezing = { kind: fz, n: fz === "rows" ? frozenRows() : frozenCols() };
      onMessage(`Drag to choose how many ${fz} stay in view; Esc cancels.`);
      redraw();
      return;
    }
    switch (h.area) {
      case "cell":
        // Double-click on the selection's outline jumps that way, like
        // Ctrl+arrow (Shift: selects to there), as in Excel.
        if (e.detail === 2 && !e.ctrlKey && onJump && onSelOutline(x, y)) {
          moving = null;
          onJump(outlineSide(x, y), e.shiftKey);
          break;
        }
        // The outline first, Ctrl or not: Ctrl+drag copies the block.
        // Several blocks (Ctrl not held: Ctrl+click adds a block) can be
        // dragged by the active one's outline onto another file's tab.
        const multi = tab.extra.length > 0;
        if (!e.shiftKey && e.detail === 1 && onMoveCells && !readOnly && !(multi && e.ctrlKey) && onSelOutline(x, y, multi)) {
          const from = tab.drawRect;
          moving = { kind: "cells", from, startX: x, startY: y, active: false, grab: { row: h.row, col: h.col }, to: null, px: x, py: y, offset: 0, multi };
          if (tab.areas.some((a) => tab.columns.hiddenIn(a.col, a.col + a.cols))) moving.refuse = "The selection has hidden columns, so it can't be dragged. Show them first (Ctrl+Shift+0).";
          break;
        }
        if (e.ctrlKey && !e.shiftKey && onOpenLink) {
          const link = linkAt(h.row, h.col);
          if (link) {
            select({ row: h.row, col: h.col });
            onOpenLink(link);
            break;
          }
        }
        if (!e.shiftKey && !e.ctrlKey && onPickButton(x, y, h.row, h.col)) {
          if (h.row !== tab.cell.row || h.col !== tab.cell.col) select({ row: h.row, col: h.col });
          void openPick();
          break;
        }
        if (!e.shiftKey && !e.ctrlKey && e.detail === 1 && onTickBox(x, y, h.row, h.col)) {
          select({ row: h.row, col: h.col });
          void toggleTick(h.row, h.col);
          break;
        }
        // Ctrl+click adds a block (Ctrl+drag grows it); Shift+click extends the last one.
        if (e.ctrlKey && !e.shiftKey && !readOnlyAreas()) {
          addBlock({ row: h.row, col: h.col });
          drag = { kind: "select" };
          break;
        }
        if (e.shiftKey) select(tab.cell, { row: h.row, col: h.col }, true, undefined, tab.extra.length > 0);
        else select({ row: h.row, col: h.col });
        drag = { kind: "select" };
        if (e.detail === 2 && !(onActivate?.() ?? false)) startEdit();
        break;
      case "row": {
        const seam = seamAt(y, h.row);
        if (seam) {
          // On release: a menu opened while the button is still down would be closed by the same click.
          const [px, py] = [e.clientX, e.clientY];
          window.addEventListener("mouseup", () => setTimeout(() => onSeam?.(seam.row, px, py)), { once: true });
          break;
        }
        if (h.edge !== undefined) {
          const rows = selectedRowsWith(h.edge);
          if (e.detail === 2) {
            // Double-click: fit to the text (every selected row when the row is one of them).
            fitRowHeights(rows ? rowList(rows) : [h.edge]);
            break;
          }
          drag = { kind: "rowresize", row: h.edge, startY: y, startH: geom.h(h.edge) };
          break;
        }
        const r = tab.drawRect;
        if (!e.shiftKey && !e.ctrlKey && onMoveRows && !readOnly && !tab.extra.length && wholeRowsSel(r) && h.row >= r.row && h.row < r.row + r.rows) {
          moving = { kind: "rows", from: r, startX: x, startY: y, active: false, grab: { row: h.row, col: 0 }, to: null, px: x, py: y, offset: y - rowY(r.row, visibleRows()) };
          break;
        }
        if (e.ctrlKey && !e.shiftKey) addBlock({ row: h.row, col: 0 }, { row: h.row, col: fullCols });
        else if (e.shiftKey) select({ row: tab.sel.anchor.row, col: 0 }, { row: h.row, col: fullCols }, false, tab.cell, tab.extra.length > 0);
        else select({ row: h.row, col: 0 }, { row: h.row, col: fullCols }, false);
        drag = { kind: "rows" };
        break;
      }
      case "col":
        // A click on the type badge opens the menu of types for that column.
        if (!h.strip && e.button === 0 && !e.shiftKey && !e.ctrlKey && badgeAt(h.col, x)) {
          onContext(e.clientX, e.clientY, "type", h.col);
          break;
        }
        if (h.strip && e.button === 0 && !e.shiftKey && !e.ctrlKey) {
          const part = pillAt(h.col, x);
          if (part && onPill) {
            onPill(h.col, part, e.clientX, e.clientY);
            break;
          }
        }
        if (h.strip && onInsight && e.button === 0 && !e.shiftKey && !e.ctrlKey) {
          onInsight(h.col);
          break;
        }
        if (h.edge !== null) {
          const span = selectedColsWith(h.edge);
          if (e.detail === 2) {
            // Every selected column, as in Sheets (a few hundred at most:
            // each one measures the rows on screen).
            if (span) void fitCols(span.col, span.cols);
            else autoFit(h.edge);
            break;
          }
          drag = { kind: "resize", col: h.edge, startX: x, startW: tab.columns.width(h.edge) };
          break;
        }
        {
          const run = hiddenAt(x, y, h.col);
          if (run) {
            tab.columns.showRange(run.from, run.to);
            tab.bump();
            break;
          }
        }
        if (!(tab.filterButtons || filtered.has(h.col)) && hoverHead === h.col && e.button === 0) {
          const cols = visibleCols();
          const right = colX(h.col, cols) + tab.columns.width(h.col);
          if (x >= right - FILTER_BTN - 4 && tab.columns.width(h.col) > FILTER_BTN + 24) {
            e.stopPropagation();
            const r = tab.drawRect;
            if (h.col < r.col || h.col >= r.col + r.cols || !wholeColsSel(r)) select({ row: tab.firstRow, col: h.col }, { row: lastRow(), col: h.col }, false);
            const b = canvas.getBoundingClientRect();
            onContext(b.left + right - FILTER_BTN - 2, b.top + headH, "col", h.col);
            break;
          }
        }
        if ((tab.filterButtons || filtered.has(h.col)) && onFilterButton) {
          const cols = visibleCols();
          const right = colX(h.col, cols) + tab.columns.width(h.col);
          if (x >= right - FILTER_BTN - 4) {
            // The menu listens on the window for clicks elsewhere; it opens
            // during this event, so keep this click from reaching the window
            // and closing it straight away.
            e.stopPropagation();
            const r = canvas.getBoundingClientRect();
            onFilterButton(h.col, r.left + right - FILTER_BTN - 2, r.top + headH);
            break;
          }
        }
        // A double-click on the heading (not its edge) renames the column.
        if (e.detail === 2 && onRenameCol && !readOnly && !e.shiftKey && !e.ctrlKey) {
          moving = null;
          drag = null;
          onRenameCol(h.col);
          break;
        }
        {
          const r = tab.drawRect;
          if (!e.shiftKey && !e.ctrlKey && onMoveCols && !readOnly && !tab.extra.length && wholeColsSel(r) && h.col >= r.col && h.col < r.col + r.cols) {
            moving = { kind: "cols", from: r, startX: x, startY: y, active: false, grab: { row: 0, col: h.col }, to: null, px: x, py: y, offset: x - colX(r.col, visibleCols()) };
            break;
          }
        }
        if (e.ctrlKey && !e.shiftKey) addBlock({ row: tab.firstRow, col: h.col }, { row: lastRow(), col: h.col });
        else if (e.shiftKey) select({ row: tab.firstRow, col: tab.sel.anchor.col }, { row: lastRow(), col: h.col }, false, tab.cell, tab.extra.length > 0);
        else select({ row: tab.firstRow, col: h.col }, { row: lastRow(), col: h.col }, false);
        drag = { kind: "cols" };
        break;
      case "corner":
        select({ row: tab.firstRow, col: 0 }, { row: lastRow(), col: fullCols }, false);
        break;
    }
  }

  let cursor = $state("default");
  /** Run a mouse handler with reveals that do not snap. */
  function byPointer(e: MouseEvent, run: (e: MouseEvent) => void): void {
    pointerReveal = true;
    try {
      run(e);
    } finally {
      pointerReveal = false;
    }
  }
  const onMouseMove = (e: MouseEvent): void => byPointer(e, mouseMove);
  const onMouseUp = (e: MouseEvent): void => byPointer(e, mouseUp);
  const onContextMenu = (e: MouseEvent): void => byPointer(e, contextMenu);

  function mouseMove(e: MouseEvent): void {
    const [x, y] = local(e);
    if (inTotals(y) && !freezing && !moving && !drag) {
      cursor = "pointer";
      return;
    }
    if (freezing) {
      freezing.n = freezeCount(freezing.kind, x, y);
      cursor = freezing.kind === "rows" ? "row-resize" : "col-resize";
      redraw();
      return;
    }
    if (moving) {
      const m = moving;
      if (!m.active) {
        if (Math.abs(x - m.startX) < MOVE_SLOP && Math.abs(y - m.startY) < MOVE_SLOP) return;
        if (m.refuse) {
          // Say why once and drop the drag; nothing moves.
          onMessage(m.refuse);
          moving = null;
          cursor = "default";
          return;
        }
        m.active = true;
      }
      if (m.outside) {
        m.outside = false;
        onCellsOver?.(null, null);
      }
      cursor = m.kind === "cells" && e.ctrlKey ? "copy" : "grabbing";
      // Scroll when the pointer leaves the body, along the axis that moves.
      if (m.kind !== "cols") {
        if (y > viewH() - 4) view.scrollY += geom.step;
        if (y < bodyTop() && view.scrollY > 0) view.scrollY -= geom.step;
      }
      if (m.kind !== "rows") {
        if (x > viewW() - 4) view.scrollX += 40;
        if (x < bodyLeft() && view.scrollX > 0) view.scrollX -= 40;
      }
      clampScroll();
      m.px = x;
      m.py = y;
      m.to = moveTarget(m, x, y);
      redraw();
      return;
    }
    if (drag?.kind === "rowresize" && drag.row !== undefined) {
      // The dragged row follows the pointer (the other selected rows join when it is let go).
      const doc = tab.docRowsNow([drag.row]);
      if (doc) tab.applyHeights([drag.row], doc, (drag.startH ?? 0) + (y - (drag.startY ?? y)));
      cursor = "row-resize";
      tab.bump();
      redraw();
      return;
    }
    if (!drag) {
      const h = hit(x, y);
      const head = h.area === "col" && h.edge === null ? h.col : null;
      if (head !== hoverHead) {
        hoverHead = head;
        redraw();
      }
      // A link's address shows when pointed at (Ctrl+click opens it).
      const link = h.area === "cell" ? linkAt(h.row, h.col) : null;
      let rule = "";
      const cellHit = h.area === "cell" ? h : null;
      const gh = !link && cellHit ? ghostAt(cellHit.row, cellHit.col) : undefined;
      if (!gh && !link && h.area === "cell" && tab.problems.size) {
        const own = tab.problems.get(`${h.row}:${h.col}`);
        const i = own ?? tab.problems.get(`${h.row}:*`);
        const c = i === undefined ? undefined : tab.checks[i];
        if (c) rule = `Problem: ${describeCheck(c)}${own === undefined ? " (row rule)" : ""}`;
      }
      const dm = !link && cellHit ? (tab.diffMarks.get(`${cellHit.row}:${cellHit.col}`) ?? tab.diffMarks.get(`${cellHit.row}:*`)) : undefined;
      if (dm !== undefined && !gh) rule = DIFF_TIPS[dm] ?? "";
      if (!link && !gh && cellHit && tab.dateCheck?.col === cellHit.col && tab.dateMarks.has(cellHit.row)) rule = dateTip(tab.cache.get(cellHit.row, cellHit.col) ?? "");
      if (!link && !gh && cellHit && tab.fillMarked && tab.fillMarks.has(`${cellHit.row}:${cellHit.col}`))
        rule = "Left blank on purpose by the fill's stops (F7: next one; Esc or Ctrl+Z takes the marks away)";
      tip = link ? `${link}\nCtrl+click to open` : gh ? `Replace all would change this cell:\n${tab.cache.get(cellHit!.row, cellHit!.col) ?? ""}\n\u2192 ${gh.after}${gh.cut ? "\u2026" : ""}` : rule;
      const seam = h.area === "row" ? seamAt(y, h.row) : null;
      if (seam) {
        const byHand = gapByHand(seam.row);
        tip = byHand === undefined ? "" : seamWords(seam.count, byHand);
        cursor = "pointer";
        return;
      }
      gapTip = null;
      const pointer = h.area === "cell" && ((e.ctrlKey && !!linkAt(h.row, h.col)) || onTickBox(x, y, h.row, h.col) || onPickButton(x, y, h.row, h.col));
      const r = tab.drawRect;
      const grab =
        !readOnly &&
        ((h.area === "col" && h.edge === null && !!onMoveCols && wholeColsSel(r) && h.col >= r.col && h.col < r.col + r.cols) ||
          (h.area === "row" && !!onMoveRows && wholeRowsSel(r) && h.row >= r.row && h.row < r.row + r.rows) ||
          (h.area === "cell" && !!onMoveCells && !editing && onSelOutline(x, y, true)));
      const fz = onFreezeEdge(x, y);
      if (!fz && !onHandle(x, y) && h.area === "row" && h.edge !== undefined) {
        cursor = "row-resize";
        return;
      }
      cursor = fz
        ? fz === "rows"
          ? "row-resize"
          : "col-resize"
        : onHandle(x, y)
          ? "crosshair"
          : h.area === "col" && h.edge !== null
            ? "col-resize"
            : grab || (h.area === "col" && hiddenAt(x, y, h.col))
              ? grab
                ? "grab"
                : "pointer"
              : pointer
                ? "pointer"
                : "default";
      return;
    }
    if (drag.kind === "resize" && drag.col !== undefined) {
      tab.columns.setWidth(drag.col, Math.max(24, (drag.startW ?? 0) + x - (drag.startX ?? 0)));
      tab.bump();
      return;
    }
    // Drag-select, scrolling when the pointer leaves the body.
    if (y > viewH() - 4) view.scrollY += geom.step;
    if (y < bodyTop() && view.scrollY > 0) view.scrollY -= geom.step;
    if (x > viewW() - 4) view.scrollX += 40;
    if (x < bodyLeft() && view.scrollX > 0) view.scrollX -= 40;
    clampScroll();
    const h = hit(Math.min(Math.max(x, rowHeaderW), viewW() - 1), Math.min(Math.max(y, headH), viewH() - 1));
    if (h.area !== "cell") return;
    if (drag.kind === "fill") {
      fillTo = fillTarget(h.row, h.col);
      redraw();
      return;
    }
    const fullCols = Math.max(0, tab.info.cols - 1);
    if (drag.kind === "select") tab.setPrimary({ anchor: tab.sel.anchor, focus: { row: Math.max(h.row, tab.firstRow), col: h.col } });
    else if (drag.kind === "rows") tab.setPrimary({ anchor: tab.sel.anchor, focus: { row: Math.max(h.row, tab.firstRow), col: fullCols } });
    else if (drag.kind === "cols") tab.setPrimary({ anchor: tab.sel.anchor, focus: { row: lastRow(), col: h.col } });
    redraw();
  }

  /** The whole-column selection holding column `c`, when it has more than one. */
  /** The selected block when the row is one of several selected rows. */
  function selectedRowsWith(row: number): Rect | null {
    const r = tab.drawRect;
    return wholeRowsSel(r) && r.rows > 1 && row >= r.row && row < r.row + r.rows ? r : null;
  }
  /** The rows of a block, the data rows only. */
  function rowList(r: Rect): number[] {
    const out: number[] = [];
    for (let i = Math.max(r.row, tab.firstRow); i < r.row + r.rows && out.length < MAX_CUSTOM_ROWS + 1; i++) out.push(i);
    return out;
  }

  /** Give shown rows a height (Format › Row height…, the drag), on the
   *  document rows behind them. False: refused (said). */
  export async function setRowsHeight(rows: number[], px: number): Promise<boolean> {
    const doc = await tab.docRowsOf(rows);
    if (!doc) {
      onMessage("The rows could not be read: try again.");
      return false;
    }
    if (!tab.applyHeights(rows, doc, px)) {
      onMessage(`Only ${MAX_CUSTOM_ROWS.toLocaleString()} rows can have a height of their own.`);
      return false;
    }
    tab.bump();
    redraw();
    return true;
  }

  /** Back to the plain height for these shown rows. */
  export async function resetRowsHeight(rows: number[]): Promise<void> {
    const doc = await tab.docRowsOf(rows);
    if (!doc) return;
    tab.applyHeights(rows, doc, null);
    tab.bump();
    redraw();
  }

  /** Fit rows to their wrapped text (the rows on screen: only they have been read). */
  export function fitRowHeights(rows: number[]): void {
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.font = font;
    const pad = Math.round(fontPx * 0.45);
    const shownCols: number[] = [];
    for (let c = 0; c < tab.info.cols && shownCols.length < MAX_FIT_COLS; c++) if (tab.columns.width(c) > 0) shownCols.push(c);
    const MOST = 1000;
    let fitted = 0;
    let unread = 0;
    const heights: [number, number][] = [];
    for (const r of rows.slice(0, MOST)) {
      let lines = 1;
      let any = false;
      for (const c of shownCols) {
        const t = tab.cache.get(r, c);
        if (t === undefined) continue;
        any = true;
        if (!tab.columns.wraps.has(c) || !t) continue;
        const fmt = tab.columns.formats.get(c);
        const shown = fmt ? formatCell(t, fmt, dayFirstCol(tab.info.typed, c)) : t;
        lines = Math.max(lines, wrapLines(shown, Math.max(8, tab.columns.width(c) - 2 * pad), (x) => ctx.measureText(x).width, 60).length);
      }
      if (!any) {
        unread++;
        continue;
      }
      heights.push([r, lineH + (lines - 1) * textLineH]);
      fitted++;
    }
    // One height per distinct value keeps the set short.
    const byPx = new Map<number, number[]>();
    for (const [r, px] of heights) (byPx.get(px) ?? byPx.set(px, []).get(px)!).push(r);
    // The rows fitted were read, so their document rows are known.
    for (const [px, list] of byPx) {
      const doc = tab.docRowsNow(list);
      if (!doc) continue;
      if (!tab.applyHeights(list, doc, px === geom.step ? null : px)) break;
    }
    tab.bump();
    redraw();
    onMessage(
      `Fitted ${fitted.toLocaleString()} row${fitted === 1 ? "" : "s"} to their text.${unread ? ` ${unread.toLocaleString()} not on screen yet kept their height: scroll to them and fit again.` : ""}${rows.length > MOST ? ` Only the first ${MOST.toLocaleString()} were fitted.` : ""}`,
    );
  }

  function selectedColsWith(c: number): Rect | null {
    const r = tab.drawRect;
    return wholeColsSel(r) && r.cols > 1 && c >= r.col && c < r.col + r.cols ? r : null;
  }
  const MAX_FIT_COLS = 500;
  /** Cells the engine reads at once for the grid (MAX_VIEWPORT_CELLS). */
  const VIEWPORT_CELLS = 20_000;

  function mouseUp(e: MouseEvent): void {
    if (freezing) {
      const f = freezing;
      freezing = null;
      if (f.kind === "rows") {
        tab.frozenRows = f.n;
        view.scrollY = 0;
      } else {
        tab.frozenCols = f.n;
        view.scrollX = 0;
      }
      cursor = "default";
      clampScroll();
      tab.bump();
      return;
    }
    if (drag?.kind === "rowresize" && drag.row !== undefined) {
      const row = drag.row;
      const rows = selectedRowsWith(row);
      const px = tab.heightsInForce()?.custom(row) ?? null;
      drag = null;
      cursor = "default";
      // Dragging one selected row's edge sets all of them.
      if (rows && px !== null) void setRowsHeight(rowList(rows), px);
      tab.bump();
      redraw();
      return;
    }
    if (drag?.kind === "resize" && drag.col !== undefined) {
      // Dragging one selected column's edge sizes all of them.
      const span = selectedColsWith(drag.col);
      if (span) {
        tab.columns.setRange(span.col, span.cols, tab.columns.width(drag.col));
        tab.bump();
      }
    }
    if (moving) {
      const m = moving;
      moving = null;
      cursor = "default";
      if (m.outside) {
        // Let go outside the grid: over a tab means drop the cells there.
        onCellsOver?.(null, null);
        if (m.active) onCellsDropOutside?.(m.from, e.clientX, e.clientY, e.shiftKey, m.kind);
      } else if (m.active && !m.to && m.blocked) {
        onMessage("Cells can't be dropped over hidden columns. Show them first (Ctrl+Shift+0).");
      } else if (m.active && m.to && m.multi) {
        // As in Excel and Google Sheets: several blocks have no one place to land here.
        onMessage("Several blocks can be dragged onto another file's tab, not within this file. Click once to select a single block to move it here.");
      } else if (m.active && m.to) {
        if (m.kind === "cols") onMoveCols?.(m.from.col, m.from.cols, m.to.col);
        else if (m.kind === "rows") onMoveRows?.(m.from.row, m.from.rows, m.to.row);
        else onMoveCells?.(m.from, m.to.row, m.to.col, e.ctrlKey);
      } else if (!m.active) {
        // A click without a drag: select just what was clicked, as before.
        const fullCols = Math.max(0, tab.info.cols - 1);
        if (m.kind === "cols") select({ row: tab.firstRow, col: m.grab.col }, { row: lastRow(), col: m.grab.col }, false);
        else if (m.kind === "rows") select({ row: m.grab.row, col: 0 }, { row: m.grab.row, col: fullCols }, false);
        else {
          select(m.grab);
          // A Ctrl+click on a link in a cell on the selection's outline.
          const link = e.ctrlKey && !e.shiftKey && onOpenLink ? linkAt(m.grab.row, m.grab.col) : null;
          if (link) onOpenLink?.(link);
        }
      }
      redraw();
      return;
    }
    if (drag?.kind === "fill") {
      const f = fillTo;
      fillTo = null;
      redraw();
      if (f?.clear) {
        const s = tab.drawRect;
        const r = f.dir === "up" ? { row: s.row + s.rows - f.count, rows: f.count, col: s.col, cols: s.cols } : { row: s.row, rows: s.rows, col: s.col + s.cols - f.count, cols: f.count };
        select({ row: s.row, col: s.col }, f.dir === "up" ? { row: s.row + s.rows - 1 - f.count, col: s.col + s.cols - 1 } : { row: s.row + s.rows - 1, col: s.col + s.cols - 1 - f.count });
        onFillClear?.(r);
      } else if (f && f.count > 0) onFill?.(f.dir, f.count, e.ctrlKey);
    }
    drag = null;
  }

  function contextMenu(e: MouseEvent): void {
    e.preventDefault();
    const [x, y] = local(e);
    if (inTotals(y)) {
      onTotals?.(totalsCol(x), e.clientX, e.clientY);
      return;
    }
    const h = hit(x, y);
    if (h.area === "none") return;
    // The pattern pill has a menu of its own (the column is not selected by it).
    if (h.area === "col" && h.strip && pillAt(h.col, x)) {
      onContext(e.clientX, e.clientY, "pill", h.col);
      return;
    }
    // Outside the selection, a right-click picks what it is on first (as
    // in Sheets), so the menu acts on that column, row or cell.
    const r = tab.drawRect;
    const fullCols = Math.max(0, tab.info.cols - 1);
    if (h.area === "col" && h.edge === null && (h.col < r.col || h.col >= r.col + r.cols || !wholeColsSel(r)))
      select({ row: tab.firstRow, col: h.col }, { row: lastRow(), col: h.col }, false);
    else if (h.area === "row" && (h.row < r.row || h.row >= r.row + r.rows || !wholeRowsSel(r)))
      select({ row: h.row, col: 0 }, { row: h.row, col: fullCols }, false);
    else if (h.area === "cell" && (h.row < r.row || h.row >= r.row + r.rows || h.col < r.col || h.col >= r.col + r.cols))
      select({ row: h.row, col: h.col }, { row: h.row, col: h.col }, false);
    onContext(e.clientX, e.clientY, h.area, "col" in h ? h.col : -1);
  }

  function onWheel(e: WheelEvent): void {
    if (e.ctrlKey) {
      e.preventDefault();
      prefs.setZoom(prefs.data.zoom + (e.deltaY < 0 ? 0.1 : -0.1));
      return;
    }
    e.preventDefault();
    const unit = e.deltaMode === 1 ? geom.step : e.deltaMode === 2 ? viewH() : 1;
    if (e.shiftKey && e.deltaX === 0) view.scrollX += e.deltaY * unit;
    else {
      view.scrollY += e.deltaY * unit;
      view.scrollX += e.deltaX * unit;
    }
    clampScroll();
    redraw();
  }

  // ---- scrollbars ------------------------------------------------------------
  const vThumb = $derived.by(() => {
    void scrollTick;
    const track = Math.max(0, height - SCROLLBAR);
    const max = maxScrollY();
    const visible = Math.max(1, viewH() - bodyTop());
    const size = max <= 0 ? track : Math.max(28, (track * visible) / (visible + max));
    const pos = max <= 0 ? 0 : ((track - size) * view.scrollY) / max;
    return { size, pos, track, max };
  });
  const hThumb = $derived.by(() => {
    void scrollTick;
    const track = Math.max(0, width - SCROLLBAR);
    const max = maxScrollX();
    const visible = Math.max(1, viewW() - bodyLeft());
    const size = max <= 0 ? track : Math.max(28, (track * visible) / (visible + max));
    const pos = max <= 0 ? 0 : ((track - size) * view.scrollX) / max;
    return { size, pos, track, max };
  });

  function thumbDrag(axis: "x" | "y", e: PointerEvent): void {
    lastPick = "other";
    e.preventDefault();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const start = axis === "y" ? e.clientY : e.clientX;
    const startScroll = axis === "y" ? view.scrollY : view.scrollX;
    const t = axis === "y" ? vThumb : hThumb;
    const move = (ev: PointerEvent) => {
      const delta = (axis === "y" ? ev.clientY : ev.clientX) - start;
      const free = Math.max(1, t.track - t.size);
      const value = startScroll + (delta / free) * t.max;
      if (axis === "y") view.scrollY = geom.snapScroll(value, tab.firstRow + frozenRows());
      else view.scrollX = value;
      clampScroll();
      redraw();
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  }

  function trackClick(axis: "x" | "y", e: MouseEvent): void {
    lastPick = "other";
    if (e.target !== e.currentTarget) return;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const t = axis === "y" ? vThumb : hThumb;
    const at = axis === "y" ? e.clientY - r.top : e.clientX - r.left;
    const page = axis === "y" ? viewH() - bodyTop() : viewW() - bodyLeft();
    const dir = at < t.pos ? -1 : 1;
    if (axis === "y") view.scrollY += dir * page;
    else view.scrollX += dir * page;
    clampScroll();
    redraw();
  }

  // ---- inline editing ----------------------------------------------------------
  function cellRect(c: Cell): { x: number; y: number; w: number; h: number } | null {
    const rows = visibleRows();
    const cols = visibleCols();
    const inRows = (c.row >= rows.frozen.start && c.row < rows.frozen.end) || (c.row >= rows.body.start && c.row < rows.body.end);
    const inCols = c.col < cols.frozen.end || (c.col >= cols.body.start && c.col < cols.body.end);
    if (!inRows || !inCols) return null;
    return { x: colX(c.col, cols), y: rowY(c.row, rows), w: tab.columns.width(c.col), h: geom.h(c.row) };
  }

  function positionEditor(): void {
    if (!editing) return;
    const r = cellRect(editing);
    if (r) {
      editing.x = r.x;
      editing.y = r.y;
      editing.w = r.w;
      editing.h = r.h;
    }
  }

  /** The totals row's result for a column as it is now (null: not worked out yet, or out of date). */
  export function totalOf(col: number): ColumnTotal | null {
    const got = totals.get(col);
    return got && !got.stale ? got.total : null;
  }

  export function isEditing(): boolean {
    return editing !== null;
  }

  /** Edit the active cell; `initial` replaces its value (typing to start). */
  export async function startEdit(initial?: string): Promise<void> {
    if (readOnly) {
      onMessage("This file is still loading; editing starts when it has been read.");
      return;
    }
    if (editing) {
      // Keys typed before the editor took focus belong to the same edit.
      if (initial !== undefined && editor) {
        editor.value += initial;
        editing.value = editor.value;
      }
      return;
    }
    const c = { ...tab.cell };
    scrollIntoView(c);
    let value = initial ?? "";
    if (initial === undefined) {
      try {
        const t = await backend().cellText(tab.id, c.row, c.col);
        if (t.truncated) {
          onMessage("This cell is too long to edit here (over 1,048,576 characters).");
          return;
        }
        value = t.text;
        // A value that came from a formula opens as its formula.
        if (tab.hasFormulas) value = (await backend().cellFormulaOf(tab.id, c.row, c.col).catch(() => null)) ?? value;
      } catch (e) {
        onMessage(errorText(e));
        return;
      }
    }
    const r = cellRect(c) ?? { x: rowHeaderW, y: geom.step, w: 120, h: geom.step };
    pickTyped = initial !== undefined;
    enterMode = initial !== undefined;
    pickIndex = -1;
    onEditStart?.(tab);
    editing = { row: c.row, col: c.col, value, ...r };
    await tick();
    editor?.focus({ preventScroll: true });
    const end = editor?.value.length ?? 0;
    editor?.setSelectionRange(end, end);
  }

  export async function commitEdit(fill = false): Promise<boolean> {
    if (!editing) return true;
    const e = editing;
    const ok = await onCommit(e.row, e.col, editor?.value ?? e.value, fill);
    if (ok) {
      editing = null;
      pickHidden = false;
      sink?.focus({ preventScroll: true });
    }
    return ok;
  }

  /** Caret position in the open cell editor, if one is open. */
  export function editorCaret(): number | null {
    return editing && editor ? editor.selectionStart : null;
  }

  /** Put `text` into the active cell at `at` (end when null), opening the
   *  editor on the cell's value first when it is closed. */
  export async function insertText(text: string, at: number | null = null): Promise<void> {
    if (!editing) await startEdit();
    if (!editing || !editor) return;
    const pos = at === null ? editor.value.length : Math.min(at, editor.value.length);
    editor.focus({ preventScroll: true });
    editor.setRangeText(text, pos, pos, "end");
    editing.value = editor.value;
  }

  export function cancelEdit(): void {
    editing = null;
    pickHidden = false;
    sink?.focus({ preventScroll: true });
  }

  // ---- links, tick boxes and pick lists ----------------------------------------
  /** The checked address in a loaded cell, if it holds one. */
  function linkAt(row: number, col: number): string | null {
    if (tab.header && row === 0) return null;
    const t = tab.cache.get(row, col);
    return t && !tab.cache.isTruncated(row, col) ? linkOf(t) : null;
  }

  /** The pointer is on the tick box of a cell shown as a tick box. */
  function onTickBox(px: number, py: number, row: number, col: number): boolean {
    if (readOnly || tab.columns.formats.get(col)?.kind !== "checkbox" || (tab.header && row === 0)) return false;
    const t = tab.cache.get(row, col);
    if (t === undefined || tickOf(t) === null) return false;
    const r = cellRect({ row, col });
    if (!r) return false;
    const size = Math.min(14, geom.tickRoom, r.w - 6) + 6;
    const cx = r.x + r.w / 2;
    const cy = r.y + lineH / 2;
    return Math.abs(px - cx) <= size / 2 && Math.abs(py - cy) <= size / 2;
  }

  async function toggleTick(row: number, col: number): Promise<void> {
    const t = tab.cache.get(row, col);
    if (t === undefined) return;
    const others: string[] = [];
    for (let r = Math.max(tab.firstRow, row - 20); r < row + 20; r++) {
      const v = r === row ? undefined : tab.cache.get(r, col);
      if (v) others.push(v);
    }
    const next = toggled(t, others);
    if (next !== null) await onCommit(row, col, next, false);
  }

  /** The pointer is on the pick-list arrow of the active cell (of any cell
   *  with View › List arrows on every cell). */
  function onPickButton(px: number, py: number, row: number, col: number): boolean {
    const a = tab.cell;
    const here = (row === a.row && col === a.col) || prefs.data.listArrows;
    if (readOnly || !here || !listCols.has(col) || (tab.header && row === 0)) return false;
    const r = cellRect({ row, col });
    return !!r && r.w > PICK_BTN + 8 && px >= r.x + r.w - PICK_BTN - 4 && py < r.y + headH;
  }

  let pickIndex = $state(-1);
  let pickHidden = $state(false);
  /** The user typed in the editor (the list then narrows to the text). */
  let pickTyped = $state(false);
  /** Alt+Down on a column with no list: the values already in it (Excel's
   *  "Pick from drop-down list"), for the cell being edited. */
  let freePick = $state<{ col: number; values: string[] } | null>(null);
  $effect(() => {
    if (!editing && freePick) freePick = null;
  });
  const picks = $derived.by(() => {
    if (!editing || pickHidden || (tab.header && editing.row === 0)) return null;
    const values = listCols.get(editing.col) ?? (freePick?.col === editing.col ? freePick.values : undefined);
    if (!values?.length) return null;
    return pickMatches(values, pickTyped ? editing.value : "");
  });
  /** Most values a pick list of a column's own values shows. */
  const FREE_PICK_MAX = 1_000;

  /** Edit the active cell with its column's list of allowed values open
   *  (Alt+Down or the arrow). False when the column has no list. */
  export async function openPick(): Promise<boolean> {
    const a = tab.cell;
    if (tab.header && a.row === 0) return false;
    if (!listCols.has(a.col)) {
      if (readOnly) return false;
      if (locked) {
        onMessage("This file is locked, so cells can't change. Click Locked in the status bar to unlock it.");
        return true;
      }
      // No list of allowed values: offer the values already in the column.
      let values: string[];
      try {
        // Counting stops past the most a list can show.
        const t = await backend().valueTally(tab.id, { col: a.col, keep_first: tab.header, limit: FREE_PICK_MAX });
        values = t.values.map((v) => v.value).filter((v) => v !== "");
        if (!t.complete || values.length > FREE_PICK_MAX) {
          onMessage(`This column has more than ${FREE_PICK_MAX.toLocaleString()} different values, too many for a pick list. Type to get suggestions instead.`);
          return true;
        }
      } catch (e) {
        onMessage(errorText(e));
        return true;
      }
      if (!values.length) {
        onMessage("This column has no values to pick from yet.");
        return true;
      }
      values.sort((x, y) => x.localeCompare(y, undefined, { numeric: true, sensitivity: "base" }));
      pickHidden = false;
      pickTyped = false;
      if (!editing) await startEdit();
      if (!editing) return true;
      freePick = { col: a.col, values };
      pickIndex = values.indexOf(editing.value);
      return true;
    }
    pickHidden = false;
    pickTyped = false;
    if (!editing) await startEdit();
    const values = listCols.get(a.col) ?? [];
    pickIndex = editing ? values.indexOf(editing.value) : -1;
    return true;
  }

  async function choosePick(v: string): Promise<void> {
    if (!editing) return;
    editing.value = v;
    if (editor) editor.value = v;
    await commitEdit();
  }

  /** Type-ahead requests: only the newest one's answer is used. */
  let suggestAsked = 0;

  // The formula helper while a cell formula is typed (=…).
  let fxCaret = $state(0);
  const fx = $derived(editing && editing.value.startsWith("=") ? formulaHelp(editing.value, fxCaret, FUNCTIONS) : null);
  function noteFxCaret(): void {
    fxCaret = editor?.selectionStart ?? 0;
  }
  function acceptFx(): boolean {
    const s = fx?.suggest[0];
    if (!s || !editing || !editor) return false;
    const v = editing.value;
    const nv = v.slice(0, fx!.from) + s.insert + v.slice(fxCaret);
    const at = fx!.from + s.insert.length;
    editor.value = nv;
    editing.value = nv;
    editor.selectionStart = editor.selectionEnd = at;
    fxCaret = at;
    return true;
  }

  function onEditorInput(e: Event): void {
    if (!editing) return;
    const ta = e.currentTarget as HTMLTextAreaElement;
    editing.value = ta.value;
    fxCaret = ta.selectionStart ?? ta.value.length;
    pickTyped = true;
    pickHidden = false;
    pickIndex = -1;
    // Type-ahead (Calc's AutoInput): typing at the end of a one-line cell
    // offers the rest of a value already in the column, selected, so more
    // typing replaces it and Enter keeps it.
    const ie = e as InputEvent;
    const n = ++suggestAsked;
    if (
      !prefs.data.typeahead ||
      ie.inputType !== "insertText" ||
      listCols.has(editing.col) ||
      (tab.header && editing.row === 0) ||
      ta.value.includes("\n") ||
      ta.selectionStart !== ta.value.length
    )
      return;
    const typed = ta.value;
    const at = { row: editing.row, col: editing.col };
    void backend()
      .typeahead(tab.id, at.col, typed, tab.header)
      .then((s) => {
        const c = completion(typed, s);
        if (!c || n !== suggestAsked || !editing || !editor) return;
        if (editing.row !== at.row || editing.col !== at.col || editor.value !== typed) return;
        editor.value = c.text;
        editing.value = c.text;
        editor.setSelectionRange(c.from, c.text.length);
      })
      .catch(() => {});
  }

  async function onEditorKey(e: KeyboardEvent): Promise<void> {
    e.stopPropagation();
    // Tab puts in the formula helper's first suggestion.
    if (e.key === "Tab" && !e.shiftKey && !e.ctrlKey && fx?.suggest.length && acceptFx()) {
      e.preventDefault();
      return;
    }
    if (picks && picks.length && !e.ctrlKey) {
      if (e.key === "ArrowDown" && !e.altKey) {
        e.preventDefault();
        pickIndex = Math.min(picks.length - 1, pickIndex + 1);
        return;
      }
      if (e.key === "ArrowUp" && !e.altKey) {
        e.preventDefault();
        pickIndex = Math.max(-1, pickIndex - 1);
        return;
      }
      if (e.key === "Enter" && !e.shiftKey && !e.altKey && pickIndex >= 0) {
        e.preventDefault();
        await choosePick(picks[pickIndex]!);
        return;
      }
    }
    if (picks && e.key === "Escape") {
      e.preventDefault();
      pickHidden = true;
      return;
    }
    if (e.key === "ArrowDown" && e.altKey && listCols.has(editing?.col ?? -1)) {
      e.preventDefault();
      pickHidden = false;
      return;
    }
    if (e.key === "F2" && !e.ctrlKey && !e.altKey && !e.shiftKey) {
      // F2 switches between Enter mode and Edit mode.
      e.preventDefault();
      enterMode = !enterMode;
      return;
    }
    const arrow = ({ ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] } as Record<string, [number, number]>)[e.key];
    if (arrow && enterMode && !e.altKey) {
      // Enter mode: the arrow finishes the edit and moves (Shift extends);
      // with Ctrl it jumps to the edge of the data, as in Excel.
      e.preventDefault();
      if (!(await commitEdit())) return;
      if (e.ctrlKey && onJump) onJump(arrow[0] < 0 ? "up" : arrow[0] > 0 ? "down" : arrow[1] < 0 ? "left" : "right", e.shiftKey);
      else if (!e.ctrlKey) move(arrow[0], arrow[1], e.shiftKey);
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      cancelEdit();
    } else if (e.key === "Enter" && e.ctrlKey) {
      // Ctrl+Enter: put the value into every selected cell.
      e.preventDefault();
      await commitEdit(true);
    } else if ((e.key === ";" || e.key === ":") && e.ctrlKey && editor) {
      // Ctrl+; today's date, Ctrl+Shift+; the time.
      e.preventDefault();
      const s = editor.selectionStart;
      editor.setRangeText(e.shiftKey ? nowTime() : today(), s, editor.selectionEnd, "end");
    } else if (e.key === "Enter" && !e.altKey && !e.shiftKey && !e.ctrlKey) {
      e.preventDefault();
      if (await commitEdit()) advance(...enterStep(prefs.data.enterMove, false));
    } else if (e.key === "Enter" && e.shiftKey && !e.altKey) {
      e.preventDefault();
      if (await commitEdit()) advance(...enterStep(prefs.data.enterMove, true));
    } else if (e.key === "Enter" && e.altKey && editor) {
      // Alt+Enter: a line break inside the cell.
      e.preventDefault();
      const s = editor.selectionStart;
      editor.setRangeText("\n", s, editor.selectionEnd, "end");
    } else if (e.key === "Tab") {
      e.preventDefault();
      if (await commitEdit()) advance(0, e.shiftKey ? -1 : 1);
    }
  }

  function pad2(n: number): string {
    return String(n).padStart(2, "0");
  }
  export function today(): string {
    const d = new Date();
    return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
  }
  export function nowTime(): string {
    const d = new Date();
    return `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
  }

  function onSinkInput(e: Event): void {
    if ((e as InputEvent).isComposing) return;
    const text = sink.value;
    sink.value = "";
    if (text) void startEdit(text);
  }

  /** Where to open a column's filter menu (window coordinates). */
  export function headerPoint(col: number): { x: number; y: number } {
    const r = canvas.getBoundingClientRect();
    const cols = visibleCols();
    const x = colX(col, cols) + tab.columns.width(col) - FILTER_BTN - 2;
    return { x: r.left + Math.max(rowHeaderW, x), y: r.top + headH };
  }

  /** Where to open Filter columns (window coordinates). */
  export function cornerPoint(): { x: number; y: number } {
    const r = canvas.getBoundingClientRect();
    return { x: r.left + CORNER_BTN_X, y: r.top + headH };
  }

  /** A column's title as the header shows it. */
  export function title(col: number): string {
    return colTitle(col);
  }

  export function focus(): void {
    sink?.focus({ preventScroll: true });
  }

  $effect(() => {
    const t = tab;
    t.redraws.add(redraw);
    return () => {
      t.redraws.delete(redraw);
    };
  });

  onMount(() => {
    readColors();
    const ro = new ResizeObserver(() => {
      width = host.clientWidth;
      height = host.clientHeight;
    });
    ro.observe(host);
    // The grid scrolls itself; never let the browser scroll the host box
    // (it would when focusing the editor near an edge).
    const noNativeScroll = () => {
      host.scrollTop = 0;
      host.scrollLeft = 0;
    };
    host.addEventListener("scroll", noNativeScroll);
    const media = matchMedia("(prefers-color-scheme: dark)");
    const onScheme = () => {
      readColors();
      redraw();
    };
    media.addEventListener("change", onScheme);
    forced.addEventListener("change", onScheme);
    // The outline stops while the window is hidden or motion is turned off, and starts again after.
    stillMotion.addEventListener("change", redraw);
    document.addEventListener("visibilitychange", redraw);
    const onBlur = () => {
      windowFocused = false;
      stopAnts();
    };
    const onFocus = () => {
      windowFocused = true;
      redraw();
    };
    window.addEventListener("blur", onBlur);
    window.addEventListener("focus", onFocus);
    // Moved to a screen with another scale (DPR): both canvases are sized again.
    let dprMedia: MediaQueryList | null = null;
    const onDpr = () => {
      dprMedia?.removeEventListener("change", onDpr);
      dprMedia = matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
      dprMedia.addEventListener("change", onDpr);
      redraw();
    };
    onDpr();
    window.addEventListener("mouseup", onMouseUp);
    // A block dragged out of the grid (onto a tab) is followed over the rest
    // of the window; the canvas only hears the pointer while it is on it.
    const onWindowMove = (e: MouseEvent) => {
      const m = moving;
      // Nothing at all unless a move is under way and the pointer has left the grid (no tab
      // lookups while it is still over the grid).
      if (!m || !m.active || !onCellsOver) return;
      const r = canvas.getBoundingClientRect();
      if (e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom) return;
      // Whole columns or rows leave for a tab only upwards (the tab bar is above the grid): past
      // the other edges they still scroll the grid to their new place.
      if (m.kind !== "cells" && e.clientY >= r.top) return;
      m.outside = true;
      m.to = null;
      m.ox = e.clientX;
      m.oy = e.clientY;
      cursor = e.shiftKey ? "grabbing" : "copy";
      onCellsOver(e.clientX, e.clientY, m.kind, e.shiftKey);
      redraw();
    };
    window.addEventListener("mousemove", onWindowMove);
    // Esc while dragging to move: drop nothing.
    const onKey = (e: KeyboardEvent) => {
      if ((moving || freezing) && e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        cancelMove();
      }
      onShift(e);
    };
    // Shift pressed or let go over a tab: the status line says copy or move again at once.
    const onShift = (e: KeyboardEvent) => {
      const m = moving;
      if (e.key !== "Shift" || !m?.active || !m.outside || m.ox === undefined || m.oy === undefined) return;
      cursor = e.shiftKey ? "grabbing" : "copy";
      onCellsOver?.(m.ox, m.oy, m.kind, e.shiftKey);
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("keyup", onShift, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("keyup", onShift, true);
      ro.disconnect();
      host.removeEventListener("scroll", noNativeScroll);
      media.removeEventListener("change", onScheme);
      forced.removeEventListener("change", onScheme);
      stillMotion.removeEventListener("change", redraw);
      document.removeEventListener("visibilitychange", redraw);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("focus", onFocus);
      dprMedia?.removeEventListener("change", onDpr);
      stopAnts();
      window.removeEventListener("mouseup", onMouseUp);
      window.removeEventListener("mousemove", onWindowMove);
      if (frame) cancelAnimationFrame(frame);
    };
  });
</script>

<div
  class="grid"
  bind:this={host}
  role="grid"
  aria-label="Data grid"
  aria-rowcount={tab.info.rows}
  aria-colcount={tab.info.cols}
  style:cursor
>
  <textarea
    bind:this={sink}
    class="sink"
    data-grid-focus
    aria-label="Grid keyboard input"
    autocomplete="off"
    spellcheck="false"
    oninput={onSinkInput}
    oncompositionend={onSinkInput}
  ></textarea>
  <canvas
    bind:this={canvas}
    onmousedown={onMouseDown}
    onmousemove={onMouseMove}
    onmouseleave={() => {
      if (hoverHead !== null) {
        hoverHead = null;
        redraw();
      }
    }}
    title={tip || undefined}
    oncontextmenu={onContextMenu}
    onwheel={onWheel}
  ></canvas>
  <!-- The copy/cut outline: its own layer, so its animation never redraws the grid. -->
  <canvas class="ants" bind:this={antsCanvas} aria-hidden="true"></canvas>
  {#if onColumnsButton}
    <!-- The corner's drawn button, as a real one for the keyboard and screen readers. -->
    <button
      type="button"
      class="corner-filter"
      aria-label="Filter columns"
      aria-haspopup="dialog"
      title="Filter columns"
      style:left="{CORNER_BTN_X}px"
      style:top="{(lineH - Math.min(FILTER_BTN, lineH - 6)) / 2}px"
      style:width="{FILTER_BTN}px"
      style:height="{Math.min(FILTER_BTN, lineH - 6)}px"
      onclick={() => {
        const p = cornerPoint();
        onColumnsButton(p.x, p.y);
      }}
      oncontextmenu={(e) => {
        e.preventDefault();
        onContext(e.clientX, e.clientY, "corner", 0);
      }}
      onkeydown={(e) => {
        if (e.key === "Enter" || e.key === " ") e.stopPropagation();
      }}
    ></button>
  {/if}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="vbar" style:height="{vThumb.track}px" onclick={(e) => trackClick("y", e)}>
    <div class="thumb" style:height="{vThumb.size}px" style:top="{vThumb.pos}px" onpointerdown={(e) => thumbDrag("y", e)}></div>
  </div>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="hbar" style:width="{hThumb.track}px" onclick={(e) => trackClick("x", e)}>
    <div class="thumb" style:width="{hThumb.size}px" style:left="{hThumb.pos}px" onpointerdown={(e) => thumbDrag("x", e)}></div>
  </div>
  {#if editing}
    <textarea
      bind:this={editor}
      class="editor"
      spellcheck={prefs.data.spellcheck}
      style:left="{editing.x}px"
      style:top="{editing.y}px"
      style:min-width="{editing.w}px"
      style:height="{Math.max(editing.h, editing.value.includes('\n') ? editing.h * 3 : editing.h)}px"
      style:font
      value={editing.value}
      oninput={onEditorInput}
      onkeydown={onEditorKey}
      onkeyup={noteFxCaret}
      onclick={noteFxCaret}
      onblur={() => void commitEdit()}
      aria-label="Cell editor"
      aria-autocomplete={picks ? "list" : undefined}
    ></textarea>
    {#if fx && (fx.hint || fx.suggest.length)}
      <div
        class="fxhelp"
        role="status"
        style:left="{editing.x}px"
        style:top="{Math.max(0, editing.y - geom.step - 2)}px"
      >
        {#if fx.suggest.length}<span class="fxs">{fx.suggest.map((s) => s.label).join("  ")}</span> <span class="fxk">Tab</span>{/if}
        {#if fx.hint}<span class="fxh">{fx.hint}</span>{/if}
      </div>
    {/if}
    {#if picks}
      <div
        class="picks"
        role="listbox"
        aria-label={freePick ? "Values in this column" : "Allowed values"}
        style:left="{editing.x}px"
        style:top="{editing.y + Math.max(editing.h, editing.value.includes('\n') ? editing.h * 3 : editing.h)}px"
        style:min-width="{Math.max(editing.w, 160)}px"
        style:font
      >
        {#each picks as v, i (i)}
          <!-- Mousedown keeps the editor focused, so it does not commit first. -->
          <div
            class="pick"
            class:on={i === pickIndex}
            role="option"
            tabindex="-1"
            aria-selected={i === pickIndex}
            onmousedown={(e) => {
              e.preventDefault();
              void choosePick(v);
            }}
          >
            {v === "" ? "(blank)" : v}
          </div>
        {:else}
          <div class="pick none">{freePick ? "No value in this column starts like that" : "Not in the list of allowed values"}</div>
        {/each}
      </div>
    {/if}
  {/if}
</div>

<style>
  .corner-filter {
    position: absolute;
    padding: 0;
    margin: 0;
    border: none;
    background: transparent;
    cursor: pointer;
  }
  .corner-filter:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .grid {
    position: relative;
    overflow: hidden;
    outline: none;
    background: var(--surface);
    min-height: 0;
    user-select: none;
  }
  canvas {
    position: absolute;
    left: 0;
    top: 0;
    display: block;
  }
  canvas.ants {
    pointer-events: none;
  }
  .vbar,
  .hbar {
    position: absolute;
    background: var(--bg);
  }
  .vbar {
    right: 0;
    top: 0;
    width: 12px;
  }
  .hbar {
    left: 0;
    bottom: 0;
    height: 12px;
  }
  .thumb {
    position: absolute;
    background: var(--border);
    border-radius: 6px;
    cursor: default;
  }
  .vbar .thumb {
    left: 2px;
    width: 8px;
  }
  .hbar .thumb {
    top: 2px;
    height: 8px;
  }
  .thumb:hover {
    background: var(--muted);
  }
  .sink {
    position: absolute;
    left: 0;
    top: 0;
    width: 1px;
    height: 1px;
    opacity: 0;
    padding: 0;
    border: 0;
    resize: none;
    pointer-events: none;
  }
  .fxhelp {
    position: absolute;
    z-index: 4;
    max-width: 70vw;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 1px 6px;
    font: 12px ui-monospace, Consolas, monospace;
    pointer-events: none;
  }
  .fxhelp .fxk {
    color: var(--muted);
  }
  .fxhelp .fxh {
    margin-left: 8px;
    color: var(--muted);
  }
  .picks {
    position: absolute;
    z-index: 3;
    max-height: 240px;
    max-width: 60vw;
    overflow-y: auto;
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 4px;
    box-shadow: 0 6px 18px rgb(0 0 0 / 0.18);
    padding: 2px 0;
  }
  .pick {
    padding: 3px 10px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    cursor: default;
  }
  .pick:hover,
  .pick.on {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
  }
  .pick.none {
    color: var(--muted);
    font-style: italic;
  }
  .editor {
    position: absolute;
    z-index: 2;
    margin: 0;
    padding: 0 0.45em;
    border: 2px solid var(--accent);
    background: var(--surface);
    color: var(--text);
    resize: none;
    outline: none;
    line-height: 1.6;
    max-width: 60vw;
    box-shadow: 0 4px 16px rgb(0 0 0 / 0.18);
    field-sizing: content;
  }
</style>
