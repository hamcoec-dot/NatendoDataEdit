<script lang="ts">
  // Filter columns: show only the columns whose name or values match, with a live count.
  import { onMount, untrack } from "svelte";
  import type { ColumnQuery } from "./backend";
  import { columnPreview, columnTest, type LookAt, type Preview } from "./colfilter";
  import CondEditor from "./CondEditor.svelte";
  import { emptyForm, type CondForm } from "./filters";

  interface Props {
    doc: number;
    /** The first row holds the titles. */
    header: boolean;
    onApply: (query: ColumnQuery, matches: boolean[]) => void;
    onClose: () => void;
  }
  let { doc, header, onApply, onClose }: Props = $props();

  let look = $state<LookAt>("name");
  let every = $state(false);
  let first = $state<CondForm>(emptyForm());
  let second = $state<CondForm | null>(null);
  let or = $state(false);
  let preview = $state<Preview>({ state: "counting" });
  let box: HTMLDivElement;
  const counter = columnPreview(untrack(() => doc), (p) => (preview = p));

  const conditions = $derived(look === "name" || look === "values");
  $effect(() => {
    const test = columnTest(look, every, first, second, or);
    const keep_first = header;
    untrack(() => counter.ask(typeof test === "string" ? test : { test, keep_first }));
  });

  const ready = $derived(preview.state === "done" && preview.count > 0);

  function apply(): void {
    if (preview.state === "done" && preview.count > 0) onApply(preview.query, preview.matches);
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

  onMount(() => {
    box.querySelector<HTMLInputElement>("input:checked")?.focus();
    return () => counter.stop();
  });
</script>

<div class="backdrop" role="presentation">
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="colfilter-title" tabindex="-1" bind:this={box} onkeydown={onKey}>
    <h2 id="colfilter-title">Filter columns</h2>
    <fieldset>
      <legend>Look at</legend>
      <label><input type="radio" name="look" value="name" bind:group={look} /> Column names</label>
      <label><input type="radio" name="look" value="values" bind:group={look} /> Column values (rows showing now{header ? ", not the title row" : ""})</label>
      <label><input type="radio" name="look" value="not_empty" bind:group={look} /> Leave out empty columns</label>
      <label><input type="radio" name="look" value="varied" bind:group={look} /> Leave out columns with one value only</label>
    </fieldset>
    {#if look === "name" && !header}
      <p class="muted">This file has no title row, so the names are the column letters (A, B, C…).</p>
    {/if}
    {#if look === "values"}
      <fieldset>
        <legend>Show a column when</legend>
        <label><input type="radio" name="how" checked={!every} onchange={() => (every = false)} /> any value matches</label>
        <label><input type="radio" name="how" checked={every} onchange={() => (every = true)} /> every value matches (empty cells count too)</label>
      </fieldset>
    {/if}
    {#if conditions}
      <div class="conds">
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
        <p class="muted">Dates like 2026-11-12, 11/12/2026 or 12 Nov 2026. Wildcards: * any text, ? one character.</p>
      </div>
    {/if}
    <p role="status" class:err={preview.state === "error"}>
      {#if preview.state === "counting"}
        Counting…
      {:else if preview.state === "error"}
        {preview.message}
      {:else}
        {preview.count.toLocaleString()} of {preview.matches.length.toLocaleString()} columns match
      {/if}
    </p>
    <div class="buttons">
      <button type="button" class="primary" disabled={!ready} onclick={apply}>OK</button>
      <button type="button" onclick={onClose}>Cancel</button>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgb(0 0 0 / 0.35);
    display: grid;
    place-items: center;
    z-index: 50;
    padding: 16px;
  }
  .dialog {
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 18px 20px 14px;
    width: min(460px, 100%);
    max-height: 90vh;
    overflow: auto;
    box-shadow: 0 12px 40px rgb(0 0 0 / 0.3);
    outline: none;
    font-size: 13px;
  }
  h2 {
    font-size: 16px;
    margin: 0 0 10px;
  }
  fieldset {
    border: none;
    padding: 0;
    margin: 0 0 10px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  legend {
    font-weight: 600;
    margin-bottom: 4px;
  }
  .conds {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .join,
  .buttons {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .buttons {
    justify-content: flex-end;
  }
  button {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 3px 12px;
    cursor: pointer;
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }
  button.link {
    border: none;
    background: none;
    color: var(--accent);
    padding: 2px 0;
    text-align: left;
  }
  .muted {
    color: var(--muted);
    margin: 0 0 8px;
  }
  .err {
    color: #c0392b;
  }
</style>
