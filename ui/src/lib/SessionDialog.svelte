<script lang="ts">
  // Open session: what a session file holds, shown BEFORE anything opens.
  // Tick the tabs to open; a network file starts unticked ("Network file, not
  // checked"); Find it… points a missing file at where it is now. Nothing
  // opens until Open is pressed.
  import FormShell from "./FormShell.svelte";
  import { startTicks, type OpenMode } from "./sessions";
  import type { SessionPreview, SessionPreviewRow } from "./backend";

  interface Props {
    preview: SessionPreview;
    /** Tabs are open now: Replace or Add is asked. */
    tabsOpen: boolean;
    mode: OpenMode;
    /** The session's look differs from the one in use. */
    lookDiffers: boolean;
    putLook: boolean;
    onFind: (row: SessionPreviewRow) => Promise<SessionPreviewRow | null>;
    onOpen: (o: { ticked: number[]; mode: OpenMode; putLook: boolean }) => void;
    onClose: () => void;
  }
  let { preview, tabsOpen, mode: m0, lookDiffers, putLook: pl0, onFind, onOpen, onClose }: Props = $props();
  // svelte-ignore state_referenced_locally
  let rows = $state<SessionPreviewRow[]>(preview.rows.map((r) => ({ ...r })));
  // svelte-ignore state_referenced_locally
  let ticked = $state<Set<number>>(startTicks(preview.rows));
  // svelte-ignore state_referenced_locally
  let mode = $state<OpenMode>(m0);
  // svelte-ignore state_referenced_locally
  let putLook = $state(pl0);

  /** Replace closes the open tabs, so a file that is open now comes back from the session (ticked); Add leaves it be (unticked). */
  function syncOpen(): void {
    if (!tabsOpen) return;
    const next = new Set(ticked);
    for (const r of rows) if (r.status === "open") (mode === "replace" ? next.add(r.id) : next.delete(r.id));
    ticked = next;
  }
  syncOpen();

  const WORDS: Record<string, string> = { ok: "", changed: "changed since", missing: "missing", open: "already open", private: "private: left out", network: "Network file, not checked", refused: "refused", encrypted: "encrypted: layout only" };
  const canTick = (r: SessionPreviewRow) => r.status !== "missing" && r.status !== "refused" && r.status !== "private";
  function toggle(r: SessionPreviewRow): void {
    const next = new Set(ticked);
    if (!next.delete(r.id)) next.add(r.id);
    ticked = next;
  }
  async function find(r: SessionPreviewRow): Promise<void> {
    const got = await onFind(r);
    if (!got) return;
    rows = rows.map((x) => (x.id === got.id ? { ...got } : x));
    if (got.ticked && got.status !== "network") ticked = new Set([...ticked, got.id]);
  }
  const count = $derived([...ticked].filter((id) => rows.some((r) => r.id === id && canTick(r))).length);
  function open(): void {
    if (count) onOpen({ ticked: [...ticked].filter((id) => rows.some((r) => r.id === id && canTick(r))), mode, putLook: lookDiffers && putLook });
  }
</script>

<FormShell title={`Open session: ${preview.name}`} wide {onClose} onEnter={open}>
  <p class="note">Nothing opens until you press Open. Tick the tabs to open.{preview.layout_only ? " This session was saved as layout only (no filters or rules)." : ""}</p>
  {#each preview.notes as n (n)}<p class="note" role="status">{n}</p>{/each}
  {#if tabsOpen}
    <fieldset class="mode">
      <legend>Tabs open now</legend>
      <label><input type="radio" name="sess-mode" value="replace" bind:group={mode} onchange={syncOpen} /> Replace open tabs</label>
      <label><input type="radio" name="sess-mode" value="add" bind:group={mode} onchange={syncOpen} /> Add to open tabs</label>
    </fieldset>
  {/if}
  <ul class="rows" aria-label="Tabs in the session">
    {#each rows as r (r.id)}
      <li data-status={r.status}>
        <label title={r.note ?? undefined}>
          <input type="checkbox" checked={ticked.has(r.id) && canTick(r)} disabled={!canTick(r)} onchange={() => toggle(r)} />
          <span class="name">{r.name}</span>
          <span class="folder">{r.folder}</span>
          {#if r.window}<span class="tag">second window</span>{/if}
          {#if r.active}<span class="tag">front</span>{/if}
          {#if r.status !== "ok"}<span class="status">{WORDS[r.status] ?? r.status}</span>{/if}
          {#if r.note && r.note !== WORDS[r.status]}<span class="note-inline">{r.note}</span>{/if}
          {#if r.rel_used}<span class="tag">found beside the session file</span>{/if}
        </label>
        {#if r.status === "missing"}<button type="button" onclick={() => void find(r)}>Find it…</button>{/if}
      </li>
    {/each}
  </ul>
  {#if lookDiffers}
    <label class="look"><input type="checkbox" bind:checked={putLook} /> Also put back the zoom and look</label>
  {/if}
  {#snippet buttons()}
    <button type="button" onclick={onClose}>Cancel</button>
    <button type="button" class="primary" data-enter disabled={count === 0} onclick={open}>Open{count > 1 ? ` ${count} files` : ""}</button>
  {/snippet}
</FormShell>

<style>
  .note {
    margin: 0 0 8px;
    color: var(--muted);
  }
  .mode {
    border: 1px solid var(--border);
    border-radius: 6px;
    margin: 0 0 8px;
    display: flex;
    gap: 16px;
  }
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 50vh;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 10px;
  }
  label {
    display: flex;
    flex: 1;
    min-width: 0;
    gap: 8px;
    align-items: baseline;
  }
  .name {
    font-weight: 600;
    white-space: nowrap;
  }
  .folder,
  .note-inline {
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .status,
  .tag {
    font-size: 0.85em;
    color: var(--accent);
    white-space: nowrap;
  }
  .look {
    margin-top: 8px;
  }
</style>
