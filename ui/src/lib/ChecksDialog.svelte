<script lang="ts">
  // Data checks: rules a column's cells (or a whole row) must meet. Run
  // lists the problems (click one to go there); problems can be marked on
  // the grid and the table can show only rows with problems. Checks are
  // kept with views and can be saved to a file the command line reads.
  import { showing } from "./clipmark";
  import { untrack } from "svelte";
  import { backend, errorText, type Check, type CheckKind, type CheckReport, type CheckSpec, type Compare, type RuleSuggestion, type TableCheck, type TableCheckKind } from "./backend";
  import FormShell from "./FormShell.svelte";
  import ReportTabButton from "./ReportTabButton.svelte";
  import AllNone from "./AllNone.svelte";
  import { CHECK_KINDS, CHECK_PATTERNS, TABLE_CHECK_KINDS, describeCheck, describeTableCheck, localDays, newCheck, newTableCheck, tableColRef } from "./m8";

  interface Props {
    doc: number;
    titles: string[];
    col: number;
    header: boolean;
    checks: Check[];
    /** Rules about the whole table. */
    tableChecks?: TableCheck[];
    marked: boolean;
    /** Keep these checks on the tab (and mark problems when `mark`). */
    onApply: (checks: Check[], mark: boolean, tableChecks: TableCheck[]) => void;
    /** Open with the table checks in view (and one added when there are none). */
    focusTable?: boolean;
    onGoto: (row: number, col: number | null) => void;
    onShowProblems: (spec: CheckSpec) => void;
    onClose: () => void;
    /** Set when the rules came from a file beside the table (its name shows, and the file can be removed). */
    rulesFile?: string;
    /** The open files (this one too), for "value must exist in" rules: name, column titles, data revision. */
    others?: { id: number; name: string; titles: string[]; data_revision: number }[];
  }
  let { doc, titles, col, header, checks, tableChecks = [], marked, onApply, onGoto, onShowProblems, onClose, rulesFile = "", others = [], focusTable = false }: Props = $props();
  /** A table a rule read has changed since the run (its result is out of date). */
  const stale = (u: { doc: number; data_revision: number }): boolean => {
    const o = others.find((x) => x.id === u.doc);
    return !o || o.data_revision !== u.data_revision;
  };

  let list = $state<Check[]>(untrack(() => structuredClone($state.snapshot(checks))));
  let tlist = $state<TableCheck[]>(untrack(() => {
    const t = structuredClone($state.snapshot(tableChecks)) as TableCheck[];
    return focusTable && !t.length ? [newTableCheck("aggregate", col)] : t;
  }));
  /** Most table checks (the engine's MAX_TABLE_CHECKS). */
  const MAX_TABLE = 50;
  function addTable(): void {
    if (tlist.length < MAX_TABLE) tlist = [...tlist, newTableCheck("row_count", col)];
  }
  function setTableKind(i: number, type: TableCheckKind["type"]): void {
    tlist[i] = { name: tlist[i]?.name ?? null, ...newTableCheck(type, col) };
    report = null;
  }
  /** Put a column's figure into a formula (title in brackets, a `]` written twice). */
  function insertFigure(i: number, fn: string, x: number): void {
    const k = tlist[i]?.kind;
    if (k?.type !== "aggregate") return;
    const part = `${fn}(${tableColRef(titles[x] ?? "", x)})`;
    k.expr = k.expr.trim() ? `${k.expr.trimEnd()} ${part}` : part;
    report = null;
  }
  const COMPARES: { v: Compare; label: string }[] = [
    { v: "equals", label: "exactly" },
    { v: "at_least", label: "at least" },
    { v: "at_most", label: "at most" },
  ];
  const FIGURES = ["SUM", "COUNT", "COUNTA", "COUNTBLANK", "DISTINCT", "MIN", "MAX", "AVERAGE"];
  const whole = (s: string): number => Math.max(0, Math.floor(numOrNull(s) ?? 0));
  let tableEl = $state<HTMLElement | null>(null);
  $effect(() => {
    if (focusTable && tableEl) untrack(() => tableEl?.scrollIntoView({ block: "nearest" }));
  });
  let mark = $state(untrack(() => marked || checks.length === 0));
  let report = $state<CheckReport | null>(null);
  let problem = $state("");
  let running = $state(false);
  let kept = $state("");
  let suggestions = $state<(RuleSuggestion & { on: boolean })[] | null>(null);
  let suggesting = $state(false);

  /** Ready-made rules for the column this dialog was opened on. */
  const PRESETS: { id: string; label: string; make: () => Check | null }[] = [
    { id: "digits5", label: "5 digits (like a ZIP code)", make: () => ({ col, name: "5 digits", kind: { type: "pattern", pattern: { text: "[0-9]{5}", kind: "regex", match_case: false, whole_cell: true } } }) },
    { id: "trim", label: "No spaces at the start or end", make: () => (titles[col] ? { col: null, name: "No spaces at the start or end", kind: { type: "expression", expr: `TRIM([${titles[col]}]) = [${titles[col]}]` } } : null) },
    { id: "iso", label: "A real date written YYYY-MM-DD", make: () => ({ col, kind: { type: "date_iso" } }) },
    { id: "whole", label: "A whole number", make: () => ({ col, kind: { type: "number", min: null, max: null, whole: true } }) },
    { id: "list", label: "One of a list of values", make: () => ({ col, kind: { type: "list", values: [], match_case: false } }) },
    { id: "unique", label: "No repeats", make: () => ({ col, kind: { type: "unique", match_case: false } }) },
    { id: "required", label: "Must not be blank", make: () => ({ col, kind: { type: "required" } }) },
  ];
  function addPreset(id: string): void {
    const c = PRESETS.find((p) => p.id === id)?.make();
    if (!c) {
      problem = "That rule needs the column to have a title.";
      return;
    }
    if (list.length < MAX) list = [...list, c];
  }

  async function suggest(): Promise<void> {
    suggesting = true;
    problem = "";
    try {
      const s = await backend().suggestRules(doc, col, header);
      suggestions = s.map((x) => ({ ...x, on: true }));
      if (!s.length) problem = "Nothing to suggest: this column's values do not share one clear form.";
    } catch (e) {
      problem = errorText(e);
    } finally {
      suggesting = false;
    }
  }
  function addSuggested(): void {
    const on = (suggestions ?? []).filter((s) => s.on).map((s) => s.check);
    list = [...list, ...on].slice(0, MAX);
    suggestions = null;
    report = null;
  }

  async function keep(): Promise<void> {
    try {
      const s = spec();
      const name = await backend().checksSidecarKeep(doc, s.checks, header, s.table_checks);
      kept = list.length || tlist.length ? `Kept in ${name}.` : "No rules, so the file beside the table was removed.";
      problem = "";
    } catch (e) {
      problem = errorText(e);
    }
  }
  function forget(): void {
    list = [];
    tlist = [];
    report = null;
    suggestions = null;
    onApply([], false, []);
    kept = "Rules forgotten. A rules file beside the table is untouched: Keep with no rules removes it.";
  }

  const MAX = 200;
  /** Most columns in one unique rule's key (the engine's MAX_KEY_COLS). */
  const MAX_KEY = 8;
  function add(): void {
    if (list.length < MAX) list = [...list, newCheck("required", col)];
  }
  function remove(i: number): void {
    list = list.filter((_, k) => k !== i);
    report = null;
  }
  function setKind(i: number, type: CheckKind["type"]): void {
    const c = list[i]!;
    list[i] = newCheck(type, c.col ?? col);
    report = null;
  }
  const numOrNull = (s: string): number | null => (s.trim() === "" || Number.isNaN(Number(s)) ? null : Number(s));
  const strOrNull = (s: string): string | null => (s.trim() === "" ? null : s.trim());

  function spec(): CheckSpec {
    // A unique rule never lists its own column among the others (it may have been picked as the rule's column since).
    const checks = ($state.snapshot(list) as Check[]).map((c) => {
      if (c.kind.type !== "unique" || !c.kind.also?.length) return c;
      const also = c.kind.also.filter((a) => a !== c.col);
      return { ...c, kind: also.length ? { ...c.kind, also } : { type: "unique" as const, match_case: c.kind.match_case } };
    });
    const table_checks = $state.snapshot(tlist) as TableCheck[];
    return { checks, keep_first: header, read: { decimal_comma: false, date_order: "mdy" }, now: localDays(), table_checks };
  }
  const anything = $derived(list.length > 0 || tlist.length > 0);
  /** The rules the listed problems came from. */
  let ranSpec: CheckSpec | null = null;
  const listable = $derived(!!report && (report.problems > 0 || !!report.not_run?.length || !!report.table?.some((t) => t.ok !== true)));

  async function run(): Promise<void> {
    if (!anything || running) return;
    running = true;
    problem = "";
    try {
      const s = spec();
      ranSpec = s;
      report = await backend().runChecks(doc, s);
      onApply(s.checks, mark, s.table_checks ?? []);
    } catch (e) {
      report = null;
      problem = errorText(e);
    } finally {
      running = false;
    }
  }

  async function save(): Promise<void> {
    try {
      const name = await backend().checksSave(spec().checks);
      if (name) problem = "";
    } catch (e) {
      problem = errorText(e);
    }
  }
  async function open(): Promise<void> {
    try {
      const c = await backend().checksOpen();
      if (c) {
        list = c.filter((x) => x.col === null || x.col < titles.length);
        report = null;
      }
    } catch (e) {
      problem = errorText(e);
    }
  }
  const title = (c: number | null): string => (c === null ? "row" : titles[c] || `Column ${c + 1}`);

  // A copy made here also comes from what is listed.
  $effect(() => showing(() => others.filter((o) => JSON.stringify([list, tlist]).includes(JSON.stringify(o.name)))));
</script>

<FormShell title="Data checks" wide {onClose} onEnter={() => void run()}>
  <div class="checks">
    {#each list as c, i (i)}
      <div class="check">
        {#if c.kind.type !== "expression"}
          <select aria-label="Column" bind:value={c.col}>
            {#each titles as t, k (k)}<option value={k}>{t || `Column ${k + 1}`}</option>{/each}
          </select>
        {/if}
        <input type="text" class="name" aria-label="Rule name" placeholder="name (optional)" maxlength="100" value={c.name ?? ""} oninput={(e) => (c.name = e.currentTarget.value.trim() ? e.currentTarget.value : null)} />
        <select aria-label="Check" value={c.kind.type} onchange={(e) => setKind(i, (e.currentTarget as HTMLSelectElement).value as CheckKind["type"])}>
          {#each CHECK_KINDS as k (k.type)}<option value={k.type}>{k.label}</option>{/each}
        </select>
        {#if c.kind.type === "number"}
          {@const k = c.kind}
          <input type="text" aria-label="Smallest" placeholder="smallest" value={k.min ?? ""} oninput={(e) => (k.min = numOrNull(e.currentTarget.value))} />
          <input type="text" aria-label="Largest" placeholder="largest" value={k.max ?? ""} oninput={(e) => (k.max = numOrNull(e.currentTarget.value))} />
          <label class="row"><input type="checkbox" bind:checked={k.whole} /> whole</label>
        {:else if c.kind.type === "date"}
          {@const k = c.kind}
          <input type="text" aria-label="Earliest" placeholder="earliest (2024-01-01)" value={k.min ?? ""} oninput={(e) => (k.min = strOrNull(e.currentTarget.value))} />
          <input type="text" aria-label="Latest" placeholder="latest" value={k.max ?? ""} oninput={(e) => (k.max = strOrNull(e.currentTarget.value))} />
        {:else if c.kind.type === "length"}
          {@const k = c.kind}
          <input type="text" aria-label="Shortest" placeholder="shortest" value={k.min ?? ""} oninput={(e) => (k.min = numOrNull(e.currentTarget.value))} />
          <input type="text" aria-label="Longest" placeholder="longest" value={k.max ?? ""} oninput={(e) => (k.max = numOrNull(e.currentTarget.value))} />
        {:else if c.kind.type === "list"}
          {@const k = c.kind}
          <input class="grow" type="text" aria-label="Allowed values" placeholder="allowed values, separated by commas" value={k.values.join(", ")}
            oninput={(e) => (k.values = e.currentTarget.value.split(",").map((v) => v.trim()).filter(Boolean))} />
          <label class="row"><input type="checkbox" bind:checked={k.match_case} /> case</label>
        {:else if c.kind.type === "pattern"}
          {@const k = c.kind}
          <select aria-label="Ready-made pattern" value="" onchange={(e) => { const v = (e.currentTarget as HTMLSelectElement).value; if (v) k.pattern.text = v; (e.currentTarget as HTMLSelectElement).value = ""; }}>
            <option value="">Ready-made…</option>
            {#each CHECK_PATTERNS as p (p.name)}<option value={p.text}>{p.name}</option>{/each}
          </select>
          <input class="grow mono" type="text" aria-label="Pattern" placeholder="regular expression for the whole cell" bind:value={k.pattern.text} spellcheck="false" />
        {:else if c.kind.type === "unique"}
          {@const k = c.kind}
          <label class="row"><input type="checkbox" bind:checked={k.match_case} /> case matters</label>
          <details class="also" open={(k.also?.length ?? 0) > 0}>
            <summary>Also unique together with{k.also?.length ? `: ${k.also.map((a) => title(a)).join(", ")}` : "…"}</summary>
            <p class="sub">Two rows are repeats only when every ticked column matches too (at most {MAX_KEY - 1} more). A row blank in all of them passes.</p>
            <AllNone count={titles.length} picked={k.also ?? []} max={MAX_KEY - 1} skip={(x) => x === c.col}
              onChange={(p) => { k.also = p.length ? p : undefined; report = null; }} />
            <div class="also-list">
              {#each titles as t, x (x)}
                {#if x !== c.col}
                  <label class="row"><input type="checkbox" aria-label={`Also unique together with ${t || `Column ${x + 1}`}`} checked={k.also?.includes(x) ?? false}
                    disabled={!(k.also?.includes(x) ?? false) && (k.also?.length ?? 0) >= MAX_KEY - 1}
                    onchange={(e) => { const on = e.currentTarget.checked; const cur = (k.also ?? []).filter((a) => a !== x); const next = on ? [...cur, x].sort((a, b) => a - b) : cur; k.also = next.length ? next : undefined; report = null; }} /> {t || `Column ${x + 1}`}</label>
                {/if}
              {/each}
            </div>
          </details>
        {:else if c.kind.type === "foreign_key"}
          {@const k = c.kind}
          {@const cols = others.find((o) => o.name === k.table)?.titles}
          <select aria-label="File the value must exist in" value={k.table} onchange={(e) => { k.table = (e.currentTarget as HTMLSelectElement).value; k.column = ""; report = null; }}>
            <option value="">Open file…</option>
            {#if k.table && !others.some((o) => o.name === k.table)}<option value={k.table}>{k.table} (not open)</option>{/if}
            {#each others as o (o.id)}<option value={o.name}>{o.name}{o.id === doc ? " (this file)" : ""}</option>{/each}
          </select>
          {#if cols}
            <select aria-label="Column the value must exist in" bind:value={k.column}>
              <option value="">Column…</option>
              {#each cols as ct, x (x)}<option value={ct}>{ct}</option>{/each}
            </select>
          {:else}
            <input type="text" aria-label="Column the value must exist in" placeholder="column title" bind:value={k.column} />
          {/if}
          <label class="row"><input type="checkbox" bind:checked={k.match_case} /> case</label>
          <label class="row"><input type="checkbox" bind:checked={k.trim} /> ignore spaces at the ends</label>
          <label class="row"><input type="checkbox" bind:checked={k.allow_blank} /> blank is fine</label>
        {:else if c.kind.type === "settled_by"}
          {@const k = c.kind}
          <span class="sub">for each value of</span>
          <select aria-label="Column whose value settles it" bind:value={k.by} onchange={() => (report = null)}>
            {#each titles as t, x (x)}{#if x !== c.col}<option value={x}>{t || `Column ${x + 1}`}</option>{/if}{/each}
          </select>
          <label class="row"><input type="checkbox" bind:checked={k.match_case} /> case matters</label>
        {:else if c.kind.type === "expression"}
          {@const k = c.kind}
          <input class="grow mono" type="text" aria-label="Rule" placeholder="true when the row is right, like [Start] <= [End]" bind:value={k.expr} spellcheck="false" />
        {/if}
        {#if report && report.not_run?.some((n) => n.check === i)}<span class="count bad" title={report.not_run.find((n) => n.check === i)?.why}>not run</span>
        {:else if report}<span class="count" class:bad={(report.per_check[i] ?? 0) > 0}>{(report.per_check[i] ?? 0).toLocaleString()}</span>{/if}
        <button type="button" class="x" aria-label="Remove this check" onclick={() => remove(i)}>×</button>
      </div>
    {/each}
    <div class="check">
      <button type="button" onclick={add} disabled={list.length >= MAX}>Add a check</button>
      <select aria-label="Ready-made rule" value="" onchange={(e) => { const v = (e.currentTarget as HTMLSelectElement).value; if (v) addPreset(v); (e.currentTarget as HTMLSelectElement).value = ""; }}>
        <option value="">Ready-made rule for “{titles[col] || `Column ${col + 1}`}”…</option>
        {#each PRESETS as p (p.id)}<option value={p.id}>{p.label}</option>{/each}
      </select>
      <button type="button" onclick={() => void suggest()} disabled={suggesting}>{suggesting ? "Looking…" : "Suggest rules from this data"}</button>
    </div>
  </div>
  <div class="checks table-checks" bind:this={tableEl} aria-label="Table checks">
    <p class="sub">Table checks: rules about the whole table (counted over the rows shown).</p>
    {#each tlist as c, i (i)}
      {@const r = report?.table?.find((x) => x.check === i)}
      <div class="check">
        <select aria-label="Table check" value={c.kind.type} onchange={(e) => setTableKind(i, (e.currentTarget as HTMLSelectElement).value as TableCheckKind["type"])}>
          {#each TABLE_CHECK_KINDS as k (k.type)}<option value={k.type}>{k.label}</option>{/each}
        </select>
        <input type="text" class="name" aria-label="Table check name" placeholder="name (optional)" maxlength="100" value={c.name ?? ""} oninput={(e) => (c.name = e.currentTarget.value.trim() ? e.currentTarget.value : null)} />
        {#if c.kind.type === "row_count"}
          {@const k = c.kind}
          <select aria-label="Compare" bind:value={k.compare}>{#each COMPARES as o (o.v)}<option value={o.v}>{o.label}</option>{/each}</select>
          <input type="text" aria-label="Rows" value={k.value} oninput={(e) => (k.value = whole(e.currentTarget.value))} /> rows
        {:else if c.kind.type === "row_count_same_as"}
          {@const k = c.kind}
          <select aria-label="File with as many rows" value={k.table} onchange={(e) => { k.table = (e.currentTarget as HTMLSelectElement).value; report = null; }}>
            <option value="">Open file…</option>
            {#if k.table && !others.some((o) => o.name === k.table)}<option value={k.table}>{k.table} (not open)</option>{/if}
            {#each others as o (o.id)}{#if o.id !== doc}<option value={o.name}>{o.name}</option>{/if}{/each}
          </select>
        {:else if c.kind.type === "no_blanks"}
          {@const k = c.kind}
          <select aria-label="Column with no blanks" bind:value={k.col}>{#each titles as t, x (x)}<option value={x}>{t || `Column ${x + 1}`}</option>{/each}</select>
        {:else if c.kind.type === "distinct"}
          {@const k = c.kind}
          <select aria-label="Compare" bind:value={k.compare}>{#each COMPARES as o (o.v)}<option value={o.v}>{o.label}</option>{/each}</select>
          <input type="text" aria-label="Different values" value={k.value} oninput={(e) => (k.value = whole(e.currentTarget.value))} /> different values in
          <select aria-label="Column to count values in" bind:value={k.col}>{#each titles as t, x (x)}<option value={x}>{t || `Column ${x + 1}`}</option>{/each}</select>
        {:else if c.kind.type === "aggregate"}
          {@const k = c.kind}
          {@const tol = k.tolerance ?? { kind: "absolute" as const, value: 0.005 }}
          <input class="grow mono" type="text" aria-label="Formula" placeholder="like SUM([Early]) + SUM([Election day]) = SUM([Total])" bind:value={k.expr} spellcheck="false" />
          <select aria-label="Put in a column's figure" value="" onchange={(e) => { const v = (e.currentTarget as HTMLSelectElement).value; if (v) { const [fn, x] = v.split(":"); insertFigure(i, fn!, numOrNull(x ?? "") ?? 0); } (e.currentTarget as HTMLSelectElement).value = ""; }}>
            <option value="">Put in…</option>
            {#each FIGURES as fn (fn)}
              <optgroup label={fn}>{#each titles as t, x (x)}<option value={`${fn}:${x}`}>{fn}({t || `Column ${x + 1}`})</option>{/each}</optgroup>
            {/each}
          </select>
          <label class="row">equal within
            <input type="text" aria-label="Tolerance" value={tol.kind === "relative" ? +(tol.value * 100).toPrecision(12) : tol.value}
              oninput={(e) => { const n = Math.max(0, numOrNull(e.currentTarget.value) ?? 0); k.tolerance = { kind: tol.kind, value: tol.kind === "relative" ? n / 100 : n }; }} />
          </label>
          <select aria-label="Tolerance kind" value={tol.kind} onchange={(e) => { const kind = (e.currentTarget as HTMLSelectElement).value as "absolute" | "relative"; k.tolerance = kind === "relative" ? { kind, value: 0.0001 } : { kind, value: 0.005 }; }}>
            <option value="absolute">as an amount</option>
            <option value="relative">percent of the larger</option>
          </select>
        {/if}
        {#if r}
          {#if r.ok === null}<span class="count bad" title={r.why ?? ""}>not run</span>
          {:else}<span class="count" class:bad={!r.ok} title={`${r.actual}; wanted ${r.expected}`}>{r.ok ? "passed" : "failed"}</span>{/if}
        {/if}
        <button type="button" class="x" aria-label="Remove this table check" onclick={() => { tlist = tlist.filter((_, x) => x !== i); report = null; }}>×</button>
      </div>
    {/each}
    <div class="check">
      <button type="button" onclick={addTable} disabled={tlist.length >= MAX_TABLE}>Add a table check</button>
    </div>
  </div>
  {#if suggestions?.length}
    <div class="suggest" aria-label="Suggested rules">
      {#each suggestions as s, i (i)}
        <label class="row"><input type="checkbox" bind:checked={s.on} /> <strong>{s.check.name ?? describeCheck(s.check, titles)}</strong> <span class="sub">{s.why}</span></label>
      {/each}
      <div class="check"><button type="button" onclick={addSuggested}>Add the ticked rules</button><button type="button" onclick={() => (suggestions = null)}>Not now</button></div>
    </div>
  {/if}
  {#if rulesFile}<p class="note">These rules were read from {rulesFile} beside the table.</p>{/if}
  <p class="note">Blank cells pass every check except "Must not be blank". Checks are kept with saved views; table checks are kept with the tab and the rules file, not with views.</p>
  <label class="row"><input type="checkbox" bind:checked={mark} /> Mark problem cells on the grid</label>
  {#if report}
    {#if list.length}<p class={report.problems || report.not_run?.length ? "problem" : "good"}>
      {report.checked.toLocaleString()} rows checked: {report.problems ? `${report.rows.toLocaleString()} with problems (${report.problems.toLocaleString()} in all)` : report.not_run?.length ? "no problems found by the rules that ran" : "no problems"}.
    </p>{/if}
    {#each report.table ?? [] as r (r.check)}
      <p class={r.ok ? "good" : "problem"}>Table check {r.check + 1}, {describeTableCheck(tlist[r.check] ?? { kind: { type: "row_count", compare: "equals", value: 0 } }, titles, false)}: {r.ok === null ? `did not run: ${r.why ?? ""}` : `${r.ok ? "passed" : "failed"}: ${r.actual}${r.ok ? "" : ` (wanted ${r.expected})`}`}.</p>
    {/each}
    {#each report.not_run ?? [] as n (n.check)}
      <p class="problem">Rule {n.check + 1} did not run: {n.why}. Its rows were not checked by it, so Show only rows with problems waits until it can run.</p>
    {/each}
    {#each report.tables ?? [] as u (u.check)}
      <p class="note">Rule {u.check + 1} read {u.rows.toLocaleString()} rows of {u.table}{u.hidden ? ` (${u.hidden.toLocaleString()} rows hidden by a filter there were not read)` : ""}.{stale(u) ? ` ${u.table} has changed since: run again.` : ""}</p>
    {/each}
    {#if report.listed.length}
      <div class="table-preview" aria-label="Problems">
        <table>
          <tbody>
            {#each report.listed.slice(0, 500) as p, k (k)}
              <tr class="hit" onclick={() => onGoto(p.row, p.col)}>
                <td class="num">{p.row + 1}</td><td>{title(p.col)}</td><td>{p.value}</td><td class="sub">{describeCheck(list[p.check] ?? newCheck("required", 0), titles)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <p class="note">Click a problem to go to it.{report.listed.length < report.problems ? ` Listing the first ${report.listed.length.toLocaleString()}.` : ""}</p>
    {/if}
  {/if}
  {#if kept}<p class="good">{kept}</p>{/if}
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
  {#snippet buttons()}
    <button type="button" class="primary" onclick={() => void run()} disabled={!anything || running}>{running ? "Checking…" : "Run checks"}</button>
    <button type="button" onclick={() => onShowProblems(spec())} disabled={!list.length}>Show only rows with problems</button>
    {#if listable && !running}<ReportTabButton what="problems" ask={() => ({ kind: "checks", doc, spec: ranSpec!, rules: ranSpec!.checks.map((c) => describeCheck(c, titles)) })} />{/if}
    <button type="button" onclick={() => { const s = spec(); onApply(s.checks, mark, s.table_checks ?? []); onClose(); }}>Keep and close</button>
    <button type="button" onclick={() => void open()}>Open…</button>
    <button type="button" onclick={() => void save()} disabled={!list.length}>Save…</button>
    <button type="button" title="Writes the rules to a small file beside this file (never the table's cells: only the names, patterns and lists you typed). Not for private or encrypted files." onclick={() => void keep()}>Keep these rules with the file</button>
    <button type="button" onclick={forget} disabled={!anything}>Forget these rules</button>
    <button type="button" onclick={onClose}>Cancel</button>
  {/snippet}
</FormShell>

<style>
  .checks {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 40vh;
    overflow: auto;
  }
  .table-checks {
    max-height: 30vh;
    border-top: 1px solid var(--border);
    padding-top: 6px;
  }
  .check {
    display: flex;
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
  }
  .check input[type="text"] {
    width: 9em;
  }
  .check input.name {
    width: 11em;
  }
  .suggest {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px;
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .sub {
    color: var(--muted);
  }
  .check input.grow {
    flex: 1;
    min-width: 14em;
  }
  .mono {
    font-family: ui-monospace, Consolas, monospace;
  }
  .count {
    min-width: 4em;
    text-align: right;
    color: var(--muted);
  }
  .count.bad {
    color: var(--danger, #c0392b);
    font-weight: 600;
  }
  .x {
    width: 2em;
  }
  .also {
    flex-basis: 100%;
  }
  .also-list {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 12px;
    max-height: 9em;
    overflow: auto;
  }
  tr.hit {
    cursor: pointer;
  }
  tr.hit:hover td {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }
  td.num {
    color: var(--muted);
    text-align: right;
  }
</style>
