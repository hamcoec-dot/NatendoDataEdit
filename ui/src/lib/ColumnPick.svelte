<script lang="ts">
  // One file's columns to tick for a join into a new tab, with a search box.
  // Select all and Unselect all act on the columns the search shows.
  interface Props {
    label: string;
    titles: string[];
    /** Ticked column numbers, in file order. */
    picked: number[];
    onChange: (picked: number[]) => void;
    /** The file has more columns than are listed. */
    more?: boolean;
  }
  let { label, titles, picked, onChange, more = false }: Props = $props();
  let search = $state("");
  const shown = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return titles.map((t, c) => [t, c] as const).filter(([t]) => !q || t.toLowerCase().includes(q));
  });
  const ticked = $derived(new Set(picked));

  const set = (cols: number[]) => onChange([...new Set(cols)].sort((a, b) => a - b));
  const all = () => set([...picked, ...shown.map(([, c]) => c)]);
  function none(): void {
    const gone = new Set(shown.map(([, c]) => c));
    set(picked.filter((c) => !gone.has(c)));
  }
</script>

<fieldset class="pick" aria-label={label}>
  <legend>{label} ({picked.length} ticked)</legend>
  <div class="row">
    <input type="search" bind:value={search} placeholder="Search" aria-label={`Search columns: ${label}`} />
    <button type="button" onclick={all}>Select all</button>
    <button type="button" onclick={none}>Unselect all</button>
  </div>
  <div class="names">
    {#each shown as [t, c] (c)}
      <label class="row"><input type="checkbox" checked={ticked.has(c)} onchange={() => set(ticked.has(c) ? picked.filter((x) => x !== c) : [...picked, c])} /> {t}</label>
    {/each}
  </div>
  {#if more}<p class="note">Only the first {titles.length.toLocaleString("en-US")} columns are listed.</p>{/if}
</fieldset>

<style>
  .pick {
    flex: 1;
    min-width: 0;
  }
  .names {
    max-height: 150px;
    overflow: auto;
    margin-top: 4px;
  }
  input[type="search"] {
    flex: 1;
    min-width: 6em;
  }
</style>
