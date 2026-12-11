<script lang="ts">
  // SQLite databases (Milestone 15): open a table of a database file in a
  // new tab, or save the chosen cells as a table in a database file.
  import { showing } from "./clipmark";
  import { backend, errorText, type DocInfo } from "./backend";
  import FormShell from "./FormShell.svelte";
  import WhichCells from "./WhichCells.svelte";
  import type { CellsChoice, CellsView } from "./hiddenCells";
  import { isHidden, offered, tableLabel, tableName, type DbTable } from "./sqlite";

  interface Props {
    mode: "save" | "open";
    doc: number | null;
    docName: string;
    header: boolean;
    /** The tab on screen, for "Which cells". */
    view: CellsView;
    /** A database already chosen (opened, dropped or double-clicked). */
    start?: [string, DbTable[]] | null;
    onSaved: (rows: number) => void;
    onOpened: (info: DocInfo, note: string) => void;
    onClose: () => void;
  }
  let { mode, doc, docName, header, view, start = null, onSaved, onOpened, onClose }: Props = $props();

  let path = $state<string | null>(null);
  let tables = $state<DbTable[]>([]);
  let picked = $state("");
  // svelte-ignore state_referenced_locally
  let table = $state(tableName(docName));
  let replace = $state(false);
  let choice = $state<CellsChoice>({ ready: true, cells: null, rows: 0, said: "" });
  let problem = $state("");
  let running = $state(false);
  let all = $state(false);
  const shown = $derived(offered(tables, all));

  function take(r: [string, DbTable[]]): void {
    [path, tables] = r;
    all = false;
    picked = offered(tables, false)[0]?.name ?? "";
    problem = picked ? "" : "That database has no tables to show.";
  }
  // svelte-ignore state_referenced_locally
  if (start) take(start);

  async function pick(): Promise<void> {
    problem = "";
    try {
      const r = await backend().sqlitePick();
      if (!r) return;
      take(r);
    } catch (e) {
      problem = errorText(e);
    }
  }
  async function go(): Promise<void> {
    if (running) return;
    running = true;
    problem = "";
    try {
      if (mode === "save" && doc !== null) {
        const n = await backend().sqliteSave(doc, table.trim(), header, replace, $state.snapshot(choice).cells);
        if (n !== null) onSaved(n);
      } else if (picked) {
        const r = await backend().sqliteOpen(picked);
        onOpened(r.info, r.note);
      }
    } catch (e) {
      problem = errorText(e);
    } finally {
      running = false;
    }
  }
  const ok = $derived(mode === "save" ? choice.ready && !!table.trim() && !/^sqlite_/i.test(table.trim()) : !!picked);

  // A copy made here also comes from what is listed.
  $effect(() => showing(() => (path ? [{ database: true }] : [])));
</script>

<FormShell title={mode === "save" ? "Save as a table in a database" : "Open a table from a database"} {onClose}>
  {#if mode === "save"}
    <p class="note">Writes the cells chosen below into a SQLite database file (.sqlite or .db). A new file is created; an existing one keeps its other tables. Every column is stored as text and empty cells as NULL.</p>
    <label class="row">Table name <input type="text" bind:value={table} maxlength="128" /></label>
    <label class="row"><input type="checkbox" bind:checked={replace} /> Replace a table of the same name if the database has one</label>
    {#if doc !== null}<WhichCells {doc} {header} {view} bind:choice />{/if}
  {:else}
    <p class="note">Opens one table (or view) of a SQLite database or GeoPackage in a new tab. Shapes (geometry columns) are not shown. The database itself is only read, never changed. Reading stops if the database stops answering for a minute (a view is read for at most five minutes).</p>
    <label class="row"><button type="button" onclick={() => void pick()}>Choose the database…</button> <span class="path">{path ?? "no file chosen"}</span></label>
    {#if tables.length}
      <label class="row">Table
        <select bind:value={picked}>
          {#each shown as t (t.name)}
            <option value={t.name}>{tableLabel(t)}</option>
          {/each}
        </select>
      </label>
    {/if}
    {#if tables.some(isHidden)}
      <label class="row"><input type="checkbox" bind:checked={all} /> Show all tables (the GeoPackage's own and map tiles)</label>
    {/if}
  {/if}
  {#if problem}<p class="warn">{problem}</p>{/if}
  {#snippet buttons()}
    <button type="button" class="primary" data-enter disabled={!ok || running} onclick={() => void go()}>{mode === "save" ? (running ? "Saving…" : "Save…") : running ? "Opening…" : "Open"}</button>
    <button type="button" onclick={onClose}>Close</button>
  {/snippet}
</FormShell>

<style>
  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .warn {
    color: var(--warn, #b45309);
  }
</style>
