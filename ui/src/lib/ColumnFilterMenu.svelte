<script lang="ts">
  // Filter columns, as the row filter menu: a ticked list of the columns (with
  // how many shown rows have something in each, and a search box), or one or
  // two conditions. Ticked = showing.
  import { onMount, untrack } from "svelte";
  import { backend, type ColumnFill, type ColumnQuery } from "./backend";
  import type { Tab } from "./tab.svelte";
  import { columnLabels, columnTest, conditionChoices, countColumns, LISTED, searchColumns, tickColumns, ticksToApply, type ListedColumn, type LookAt } from "./colfilter";
  import { emptyForm, type CondForm } from "./filters";
  import CondEditor from "./CondEditor.svelte";
  import "./filtermenu.css";

  interface Props {
    tab: Tab;
    x: number;
    y: number;
    /** OK on the list: false for the columns to hide, and the hand-hidden ones to show. */
    onApply: (matches: boolean[], show: number[]) => void;
    /** OK on the Condition tab. */
    onCondition: (query: ColumnQuery) => void;
    onClear: () => void;
    onClose: () => void;
  }
  let { tab, x, y, onApply, onCondition, onClear, onClose }: Props = $props();

  // The columns as they were when the menu opened.
  const opened = untrack(() => {
    const cols = tab.columns;
    const hidden = cols.hiddenList();
    const on = cols.filtered.size > 0;
    return {
      doc: tab.id,
      count: tab.info.cols,
      header: tab.header && tab.info.rows > 0,
      keepFirst: tab.header,
      hidden,
      handHidden: new Set(hidden.filter((c) => !cols.filtered.has(c))),
      on,
      condition: on ? conditionChoices(tab.columnQuery) : null,
    };
  });
  let mode = $state<"columns" | "condition">(opened.condition ? "condition" : "columns");
  let list = $state.raw<ListedColumn[] | null>(opened.header ? null : columnLabels(opened.count, null));
  let fill = $state.raw<ColumnFill | null>(null);
  let countFailed = $state(false);
  let error = $state("");
  let search = $state("");
  let unticked = $state.raw(new Set(opened.hidden));
  let look = $state<LookAt>(opened.condition?.look ?? "name");
  let first = $state<CondForm>(opened.condition?.first ?? emptyForm());
  let second = $state<CondForm | null>(opened.condition?.second ?? null);
  let or = $state(opened.condition?.or ?? false);
  let box: HTMLDivElement;

  onMount(() => {
    if (opened.header)
      void backend()
        .firstRowNames(opened.doc)
        .catch(() => [] as string[])
        .then((names) => (list = columnLabels(opened.count, names)));
    const stop = countColumns(
      opened.doc,
      opened.keepFirst,
      (c) => (fill = c),
      () => (countFailed = true),
    );
    box.querySelector<HTMLInputElement>("input")?.focus();
    const away = (e: MouseEvent) => {
      if (!box.contains(e.target as Node)) onClose();
    };
    window.addEventListener("mousedown", away);
    return () => {
      window.removeEventListener("mousedown", away);
      stop();
    };
  });

  const found = $derived(list ? searchColumns(list, search) : []);
  const allTicked = $derived(found.every((c) => !unticked.has(c.col)));

  function toggleAll(): void {
    unticked = tickColumns(
      unticked,
      found.map((c) => c.col),
      !allTicked,
    );
  }

  function toggle(col: number): void {
    unticked = tickColumns(unticked, [col], unticked.has(col));
  }

  /** Untick the listed (or found) columns `gone` says to. */
  function untickWhere(gone: (col: number) => boolean): void {
    unticked = tickColumns(
      unticked,
      found.map((c) => c.col).filter(gone),
      false,
    );
  }

  function apply(): void {
    if (mode === "condition") {
      const test = columnTest(look, first, second, or);
      if (typeof test === "string") {
        error = test;
        return;
      }
      onCondition({ test, keep_first: opened.keepFirst });
      return;
    }
    if (!list) return;
    const r = ticksToApply(opened.count, unticked, opened.handHidden, search.trim() ? found : null);
    if (typeof r === "string") {
      error = r;
      return;
    }
    onApply(r.matches, r.show);
  }

  function onKey(e: KeyboardEvent): void {
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    } else if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement)) {
      e.preventDefault();
      apply();
    }
  }

  const left = $derived(Math.max(4, Math.min(x, window.innerWidth - 324)));
  const top = $derived(Math.max(4, Math.min(y, window.innerHeight - 470)));
</script>

<div class="fmenu" role="dialog" aria-label="Filter columns" tabindex="-1" bind:this={box} style:left="{left}px" style:top="{top}px" onkeydown={onKey}>
  <div class="modes" role="tablist">
    <button type="button" role="tab" aria-selected={mode === "columns"} class:on={mode === "columns"} onclick={() => ((mode = "columns"), (error = ""))}>Columns</button>
    <button type="button" role="tab" aria-selected={mode === "condition"} class:on={mode === "condition"} onclick={() => ((mode = "condition"), (error = ""))}>Condition</button>
  </div>

  {#if mode === "columns"}
    <input class="search" type="search" placeholder="Search columns" aria-label="Search columns" bind:value={search} oninput={() => (error = "")} />
    <div class="list" role="group" aria-label="Columns">
      {#if !list}
        <div class="muted">Listing columns…</div>
      {:else}
        <label class="row all"><input type="checkbox" checked={allTicked} onchange={toggleAll} /> (Select all)</label>
        {#each found.slice(0, LISTED) as c (c.col)}
          <label class="row" title={c.label}>
            <input type="checkbox" checked={!unticked.has(c.col)} onchange={() => toggle(c.col)} />
            <span class="v">{c.label}</span>
            {#if opened.handHidden.has(c.col)}<span class="n">hidden</span>{/if}
            <span class="n">{fill ? (fill.filled[c.col] ?? 0).toLocaleString() : countFailed ? "" : "…"}</span>
          </label>
        {/each}
        {#if found.length > LISTED}<div class="muted">{(found.length - LISTED).toLocaleString()} more; search to narrow the list.</div>{/if}
      {/if}
    </div>
    <div class="join">
      <button type="button" class="link" disabled={!fill || !list} onclick={() => untickWhere((c) => fill!.filled[c] === 0)}>Untick empty</button>
      <span class="spacer"></span>
      <button type="button" class="link" disabled={!fill || !list} onclick={() => untickWhere((c) => !!fill!.one_value[c])}>Untick one-value columns</button>
    </div>
  {:else}
    <div class="conds">
      <label class="join">
        Look at:
        <select aria-label="Look at" bind:value={look}>
          <option value="name">column name</option>
          <option value="any">any value in the column</option>
          <option value="every">every value in the column</option>
        </select>
      </label>
      <CondEditor bind:f={first} top={false} />
      {#if second}
        <div class="join">
          <label><input type="radio" name="join" checked={!or} onchange={() => (or = false)} /> And</label>
          <label><input type="radio" name="join" checked={or} onchange={() => (or = true)} /> Or</label>
          <button type="button" class="link" onclick={() => (second = null)}>Remove</button>
        </div>
        <CondEditor bind:f={second} top={false} />
      {:else}
        <button type="button" class="link" onclick={() => (second = emptyForm())}>+ Add a second condition</button>
      {/if}
      {#if look !== "name"}
        <p class="muted small">Looks at the rows showing now{opened.keepFirst ? ", not the title row" : ""}. For every value, empty cells count too.</p>
      {/if}
      <p class="muted small">Dates like 2026-11-12, 11/12/2026 or 12 Nov 2026. Wildcards: * any text, ? one character.</p>
    </div>
  {/if}

  {#if error}<div class="err" role="alert">{error}</div>{/if}
  <div class="buttons">
    <button type="button" disabled={!opened.on} onclick={onClear}>Clear column filter</button>
    <span class="spacer"></span>
    <button type="button" class="primary" onclick={apply}>OK</button>
    <button type="button" onclick={onClose}>Cancel</button>
  </div>
</div>

<style>
  select {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 3px 8px;
    flex: 1;
  }
</style>
