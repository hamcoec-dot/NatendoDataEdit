<script lang="ts">
  // One condition: the list and wording the row filter menu and Filter columns share.
  import { OPS, type CondForm, type CondKind } from "./filters";

  /** `top`: offer "Largest / smallest" (rows only). */
  let { f = $bindable(), top = true }: { f: CondForm; top?: boolean } = $props();

  function setKind(k: CondKind): void {
    f.kind = k;
    f.op = OPS[k][0]![0];
  }
</script>

<div class="cond">
  <select aria-label="Kind of rule" value={f.kind} onchange={(e) => setKind((e.currentTarget as HTMLSelectElement).value as CondKind)}>
    <option value="text">Text</option>
    <option value="number">Number</option>
    <option value="date">Date</option>
    <option value="blank">Empty</option>
    <option value="pattern">Pattern</option>
    {#if top}<option value="top">Largest / smallest</option>{/if}
  </select>
  <select aria-label="Comparison" bind:value={f.op}>
    {#each OPS[f.kind] as [v, label] (v)}<option value={v}>{label}</option>{/each}
  </select>
  {#if f.kind !== "blank"}
    <input aria-label="Value" bind:value={f.a} placeholder={f.kind === "date" ? "e.g. 2026-11-12" : f.kind === "pattern" ? (f.patternKind === "regex" ? "regular expression" : "e.g. A*-?") : f.kind === "top" ? "how many, e.g. 10" : ""} />
    {#if f.op === "between"}<span>and</span><input aria-label="Second value" bind:value={f.b} />{/if}
  {/if}
  {#if f.kind === "pattern"}
    <select aria-label="Pattern kind" bind:value={f.patternKind}>
      <option value="wildcard">wildcards (* ?)</option>
      <option value="regex">regular expression</option>
    </select>
  {/if}
  {#if f.kind === "text" || f.kind === "pattern"}
    <label><input type="checkbox" bind:checked={f.matchCase} /> Match case</label>
  {/if}
</div>

<style>
  .cond {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    align-items: center;
  }
  select,
  input {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 3px 8px;
  }
  input[type="checkbox"] {
    padding: 0;
  }
  .cond input:not([type="checkbox"]) {
    flex: 1;
    min-width: 90px;
  }
</style>
