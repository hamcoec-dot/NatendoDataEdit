<script lang="ts">
  // File > Recovery files: the copies of unsaved work and the earlier saves
  // that are kept for you, with what they take on disk, and a way to open,
  // compare and delete them. The window opens at once and fills in from the
  // backend; it shows a name, a short folder and an id, never a full path.
  // Deleting is permanent (no Recycle Bin) and always asks first, saying how
  // many and how much. A copy a tab is using cannot be ticked or deleted.
  import { backend, errorText, type DocInfo, type JournalKept } from "./backend";
  import type { DialogButton } from "./Dialog.svelte";
  import FormShell from "./FormShell.svelte";
  import RecentMenu from "./RecentMenu.svelte";
  import SearchHelp from "./SearchHelp.svelte";
  import type { ManagedItem, ManagedKind, ManagedTotals } from "./m9";

  interface Props {
    ask: (title: string, msg: string, buttons: DialogButton[], cancel: string) => Promise<string>;
    say: (text: string) => void;
    /** New tabs (a recovered copy, an earlier save, a comparison). */
    onTabs: (infos: DocInfo[]) => void;
    onClose: () => void;
  }
  let { ask, say, onTabs, onClose }: Props = $props();

  /** Rows drawn per list before "Show more" (the list itself holds up to 10,000). */
  const PAGE = 300;
  type Sort = "newest" | "oldest" | "largest" | "smallest" | "az" | "za";

  let items = $state<ManagedItem[] | null>(null);
  let totals = $state<ManagedTotals | null>(null);
  let truncated = $state(false);
  let failed = $state("");
  let text = $state("");
  /** The rows the typed search keeps (null: no search). It is answered from the last listing in memory. */
  let found = $state<Set<number> | null>(null);
  let hint = $state("");
  let asked = 0;
  // The listing the answer in `found` belongs to, and what was last shown for it.
  let foundFor: unknown = null;
  let last: ManagedItem[] = [];
  let sort = $state<Sort>("newest");
  let days = $state(30);
  let picked = $state<Set<number>>(new Set());
  let shown = $state<Record<ManagedKind, number>>({ unsaved: PAGE, earlier: PAGE });
  let menu = $state<{ x: number; y: number; r: ManagedItem } | null>(null);
  let busy = $state(false);
  /** Undo history kept after closing (a simple list: name, folder, size, date, Delete). */
  let undoKept = $state<JournalKept[]>([]);
  async function loadKept(): Promise<void> {
    undoKept = await backend().journalList().catch(() => []);
  }
  async function deleteKept(k: JournalKept): Promise<void> {
    await backend().journalDelete(k.id).catch((e: unknown) => say(errorText(e)));
    await loadKept();
  }
  void loadKept();

  async function load(): Promise<void> {
    try {
      const l = await backend().recoveryManageList();
      items = l.items;
      totals = l.totals;
      truncated = l.truncated;
      const ids = new Set(l.items.map((i) => i.id));
      picked = new Set([...picked].filter((id) => ids.has(id)));
    } catch (e) {
      failed = errorText(e);
      items ??= [];
    }
  }
  $effect(() => {
    void load();
  });

  function size(b: number): string {
    if (b >= 1 << 30) return `${(b / (1 << 30)).toFixed(1)} GB`;
    if (b >= 1 << 20) return `${(b / (1 << 20)).toFixed(1)} MB`;
    return `${Math.max(b ? 1 : 0, Math.round(b / 1024))} KB`;
  }
  function when(secs: number): string {
    if (!secs) return "an unknown time";
    return new Date(secs * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  }
  // Typing searches after a short pause. Each search has a number and only
  // the newest answer is used. The backend looks at the last listing it made
  // (nothing is read from the disk) and answers with ids; a private leftover
  // can only be found by its label, never by its name or folder.
  $effect(() => {
    void items;
    const t = text;
    const snap = items;
    if (!t.trim()) {
      asked++;
      found = null;
      foundFor = null;
      hint = "";
      return;
    }
    const timer = setTimeout(() => {
      const mine = ++asked;
      backend()
        .recoveryManageSearch(t, mine, -new Date().getTimezoneOffset())
        .then((r) => {
          if (mine !== asked || r.seq !== mine || snap !== items) return;
          foundFor = snap;
          found = new Set(r.ids);
          last = (items ?? []).filter((i) => found!.has(i.id));
          hint = r.hint ?? "";
        })
        .catch(() => {});
    }, 120);
    return () => clearTimeout(timer);
  });

  /** What the search keeps. */
  const matching = $derived.by(() => {
    // Until the answer for this text and this listing arrives, keep the last
    // matching rows (never all rows, never old ids against new rows).
    const fresh = !text.trim() || (found !== null && foundFor === items);
    const list = fresh ? (items ?? []).filter((i) => !found || found.has(i.id)) : [...last];
    const by: Record<Sort, (a: ManagedItem, b: ManagedItem) => number> = {
      newest: (a, b) => b.saved - a.saved,
      oldest: (a, b) => a.saved - b.saved,
      largest: (a, b) => b.bytes - a.bytes,
      smallest: (a, b) => a.bytes - b.bytes,
      az: (a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" }),
      za: (a, b) => b.name.localeCompare(a.name, undefined, { sensitivity: "base" }),
    };
    return list.sort(by[sort]);
  });
  const unsaved = $derived(matching.filter((i) => i.kind === "unsaved"));
  const earlier = $derived(matching.filter((i) => i.kind === "earlier"));
  const byId = $derived(new Map((items ?? []).map((i) => [i.id, i])));
  const tickedItems = $derived([...picked].map((id) => byId.get(id)).filter((i): i is ManagedItem => !!i));
  const tickedBytes = $derived(tickedItems.reduce((n, i) => n + i.bytes, 0));
  const openable = (i: ManagedItem) => !i.in_use && !i.private && !i.damaged;

  function toggle(i: ManagedItem): void {
    if (i.in_use) return;
    const next = new Set(picked);
    if (!next.delete(i.id)) next.add(i.id);
    picked = next;
  }
  const plural = (n: number, one: string, many: string) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

  /** Ask, saying how many and how much, then delete for good. */
  async function remove(list: ManagedItem[], what = ""): Promise<void> {
    const ids = list.filter((i) => !i.in_use).map((i) => i.id);
    if (!ids.length || busy) return;
    const bytes = list.filter((i) => !i.in_use).reduce((n, i) => n + i.bytes, 0);
    const a = await ask(
      `Delete ${plural(ids.length, "recovery file", "recovery files")} for good?`,
      `${what}${plural(ids.length, "file", "files")}, ${size(bytes)}, will be deleted from this computer. They do not go to the Recycle Bin and cannot be brought back. Your own files are not touched.`,
      [
        { id: "delete", label: `Delete ${plural(ids.length, "file", "files")} for good`, danger: true },
        { id: "keep", label: "Cancel", primary: true },
      ],
      "keep",
    );
    if (a !== "delete") return;
    busy = true;
    try {
      const r = await backend().recoveryManageDelete(ids);
      // The rows and the totals follow the answer: nothing is read again.
      const gone = new Set(r.removed);
      items = (items ?? []).filter((i) => !gone.has(i.id));
      picked = new Set([...picked].filter((id) => !gone.has(id)));
      totals = r.totals;
      const left = [r.in_use ? `${plural(r.in_use, "copy was", "copies were")} in use and kept` : "", r.failed ? `${plural(r.failed, "file", "files")} could not be deleted` : ""].filter(Boolean);
      say(`Deleted ${plural(r.removed.length - r.gone, "file", "files")} (${size(r.freed)} freed).${left.length ? ` ${left.join("; ")}.` : ""}`);
    } catch (e) {
      say(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function removeOlder(): Promise<void> {
    const n = Math.max(1, Math.floor(days || 0));
    try {
      const o = await backend().recoveryManageOlder(n, null);
      if (!o.ids.length) {
        say(`Nothing is older than ${plural(n, "day", "days")}.`);
        return;
      }
      const list = o.ids.map((id) => byId.get(id)).filter((i): i is ManagedItem => !!i);
      await remove(list, `Saved more than ${plural(n, "day", "days")} ago: `);
    } catch (e) {
      say(errorText(e));
    }
  }

  async function open(list: ManagedItem[]): Promise<void> {
    const todo = list.filter(openable);
    if (!todo.length || busy) return;
    busy = true;
    try {
      const tabs: DocInfo[] = [];
      for (const i of todo) {
        tabs.push(i.kind === "unsaved" ? await backend().recoveryManageOpen(i.id) : await backend().recoveryManageOpenEarlier(i.id, `saved ${when(i.saved)}`));
      }
      onTabs(tabs);
      say(todo[0]!.kind === "unsaved" ? "Recovered as a new tab. Save it (Ctrl+S) to choose where it goes; your original file was not changed." : "Opened an earlier save as a new tab. Save it under a name to keep it.");
      onClose();
    } catch (e) {
      say(errorText(e));
      void load();
    } finally {
      busy = false;
    }
  }

  async function compare(i: ManagedItem): Promise<void> {
    if (!i.can_compare || busy) return;
    busy = true;
    try {
      const r = await backend().recoveryManageCompare(i.id);
      onTabs(r);
      say("Opened the kept copy and what it changed in the file on disk. Nothing was written to your file.");
      onClose();
    } catch (e) {
      say(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function folder(): Promise<void> {
    const a = await ask(
      "Show the recovery folder?",
      "The files in these folders are plain copies of your data. They are not encrypted, and anyone who can open your Windows account can read them. Do not copy or send them. Open the folder in File Explorer?",
      [
        { id: "unsaved", label: "Unsaved work folder" },
        { id: "earlier", label: "Earlier saves folder" },
        { id: "no", label: "Cancel", primary: true },
      ],
      "no",
    );
    if (a !== "unsaved" && a !== "earlier") return;
    try {
      await backend().recoveryManageOpenFolder(a);
    } catch (e) {
      say(errorText(e));
    }
  }

  async function cleanTemp(): Promise<void> {
    const t = totals;
    if (!t?.stale_count) return;
    const a = await ask(
      "Delete leftover temporary files?",
      `${plural(t.stale_count, "temporary file", "temporary files")} (${size(t.stale_bytes)}) left by a crash more than a day ago will be deleted for good.`,
      [
        { id: "delete", label: "Delete them for good", danger: true },
        { id: "keep", label: "Cancel", primary: true },
      ],
      "keep",
    );
    if (a !== "delete") return;
    try {
      totals = await backend().recoveryManageDeleteStale();
      say("Deleted the leftover temporary files.");
    } catch (e) {
      say(errorText(e));
    }
  }

  const focused = (): number | undefined => {
    const id = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("li[data-id]")?.dataset.id;
    return id ? parseInt(id, 10) : undefined;
  };
  function keys(e: KeyboardEvent): void {
    if (e.key === "Delete") {
      e.preventDefault();
      const f = focused();
      const one = f !== undefined ? byId.get(f) : undefined;
      void remove(tickedItems.length ? tickedItems : one ? [one] : []);
    }
  }
  function entries(r: ManagedItem): { label: string; run: () => void }[] {
    const out: { label: string; run: () => void }[] = [];
    if (openable(r)) out.push({ label: "Open", run: () => void open([r]) });
    if (r.can_compare) out.push({ label: "Compare with the file on disk", run: () => void compare(r) });
    if (!r.in_use) out.push({ label: "Delete for good…", run: () => void remove(picked.has(r.id) && picked.size > 1 ? tickedItems : [r]) });
    return out;
  }
  const label = (i: ManagedItem) => (i.private ? "private file" : i.damaged ? "damaged" : "");
</script>

{#snippet list(kind: ManagedKind, rows: ManagedItem[], total: number, bytes: number, heading: string)}
  <h3>
    {heading}
    <span class="sum">{plural(total, "copy", "copies")}, {size(bytes)}{#if text.trim()} · {rows.length} match{/if}</span>
  </h3>
  {#if rows.length}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <ul class="rec-list" aria-label={heading} onkeydown={keys}>
      {#each rows.slice(0, shown[kind]) as r (r.id)}
        <li data-id={r.id} class:inuse={r.in_use} oncontextmenu={(e) => { e.preventDefault(); menu = { x: e.clientX, y: e.clientY, r }; }}>
          <label ondblclick={() => void open([r])}>
            <input type="checkbox" checked={picked.has(r.id)} disabled={r.in_use} onchange={() => toggle(r)} title={r.in_use ? "A tab is using this copy" : ""} />
            <span class="name">{r.name}</span>
            <span class="folder">{r.folder}</span>
            {#if r.in_use}<span class="flag">in use</span>{:else if label(r)}<span class="flag">{label(r)}</span>{/if}
            <span class="meta">{when(r.saved)}{#if r.rows !== null} · {r.rows.toLocaleString()} rows{/if} · {size(r.bytes)}</span>
          </label>
        </li>
      {/each}
    </ul>
    {#if rows.length > shown[kind]}
      <button type="button" class="more" onclick={() => (shown[kind] += PAGE)}>Show {Math.min(PAGE, rows.length - shown[kind]).toLocaleString()} more of {(rows.length - shown[kind]).toLocaleString()}</button>
    {/if}
  {:else}
    <p class="note">{text.trim() ? "Nothing here matches." : kind === "unsaved" ? "No copies of unsaved work are kept." : "No earlier saves are kept. Turn on “Keep earlier saves” in Options to keep them."}</p>
  {/if}
{/snippet}

<FormShell title="Recovery files" wide {onClose} onEnter={() => void open(tickedItems)}>
  <p class="note">
    These are copies kept for you: unsaved work in case the app stops, and (if you turned it on) earlier saves of your files. Deleting here is permanent; your own files are never touched. A copy a tab is using now cannot be deleted.
  </p>
  <div class="row">
    <input type="text" class="rec-search" aria-label="Search recovery files" placeholder="Search by file name or folder" autocomplete="off" spellcheck="false" bind:value={text} />
    <SearchHelp where="recovery" />
    <select aria-label="Sort by" bind:value={sort}>
      <option value="newest">Newest first</option>
      <option value="oldest">Oldest first</option>
      <option value="largest">Largest first</option>
      <option value="smallest">Smallest first</option>
      <option value="az">Name A to Z</option>
      <option value="za">Name Z to A</option>
    </select>
  </div>
  {#if hint}<p class="note qhint" role="status">{hint}</p>{/if}
  {#if !items}
    <p class="note" role="status">Looking…</p>
  {:else}
    {#if failed}<p class="note" role="alert">{failed}</p>{/if}
    {#if totals}
      <p class="note totals" role="status">
        Together {size(totals.unsaved_bytes + totals.earlier_bytes)} on disk{#if totals.free !== null}; {size(totals.free)} free on this drive{/if}.
        {#if truncated}Only the first 10,000 are listed.{/if}
        {#if picked.size}{plural(picked.size, "file", "files")} ticked ({size(tickedBytes)}).{/if}
        {#if totals.stale_count}<button type="button" class="link" onclick={() => void cleanTemp()}>{plural(totals.stale_count, "leftover temporary file", "leftover temporary files")} ({size(totals.stale_bytes)})…</button>{/if}
      </p>
      {@render list("unsaved", unsaved, totals.unsaved_count, totals.unsaved_bytes, "Unsaved work")}
      {@render list("earlier", earlier, totals.earlier_count, totals.earlier_bytes, "Earlier saves")}
    {/if}
  {/if}
  <h3 class="kept-h">Kept undo history</h3>
  {#if undoKept.length}
    <ul class="kept" aria-label="Kept undo history">
      {#each undoKept as k (k.id)}
        <li>
          <span class="kn">{k.name}</span>
          <span class="kf">{k.folder}</span>
          <span class="kd">{size(k.bytes)}, {new Date(k.saved).toLocaleDateString()}</span>
          <button type="button" onclick={() => void deleteKept(k)}>Delete</button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="note">No undo history is kept. Closing a saved file keeps its undo history for up to 30 days (Options turns this off).</p>
  {/if}
  {#if menu}
    <RecentMenu x={menu.x} y={menu.y} entries={entries(menu.r)} onClose={() => (menu = null)} />
  {/if}
  {#snippet buttons()}
    <button type="button" class="aside" onclick={() => void folder()}>Show folder…</button>
    <label class="older">
      Older than
      <input type="number" min="1" max="3650" aria-label="Days" bind:value={days} />
      days
    </label>
    <button type="button" disabled={!items?.length || busy} onclick={() => void removeOlder()}>Delete older…</button>
    <button type="button" disabled={!picked.size || busy} onclick={() => void remove(tickedItems)}>Delete ticked…</button>
    <button type="button" disabled={!tickedItems.some(openable) || busy} onclick={() => void open(tickedItems)}>Open</button>
    <button type="button" disabled={tickedItems.length !== 1 || !tickedItems[0]?.can_compare || busy} onclick={() => void compare(tickedItems[0]!)}>Compare</button>
    <button type="button" class="primary" onclick={onClose}>Close</button>
  {/snippet}
</FormShell>

<style>
  .note {
    margin: 0 0 8px;
    color: var(--muted);
  }
  .rec-search {
    flex: 1;
    min-width: 200px;
  }
  h3 {
    margin: 10px 0 4px;
    font-size: 1rem;
  }
  .sum {
    font-weight: normal;
    font-size: 0.85em;
    color: var(--muted);
    margin-left: 8px;
  }
  .rec-list {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 26vh;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  label {
    display: flex;
    width: 100%;
    box-sizing: border-box;
    align-items: baseline;
    gap: 8px;
    padding: 5px 10px;
    cursor: pointer;
    min-width: 0;
  }
  label:hover,
  label:focus-within {
    background: var(--hover, rgba(127, 127, 127, 0.12));
  }
  label:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .inuse label {
    cursor: default;
    opacity: 0.6;
  }
  .name {
    font-weight: 600;
    white-space: nowrap;
  }
  .folder {
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
    flex: 1;
  }
  .flag {
    font-size: 0.85em;
    color: var(--accent);
    white-space: nowrap;
  }
  .meta {
    margin-left: auto;
    font-size: 0.85em;
    color: var(--muted);
    white-space: nowrap;
  }
  .more {
    margin-top: 4px;
  }
  .link {
    background: none;
    border: none;
    color: var(--accent);
    text-decoration: underline;
    cursor: pointer;
    padding: 0;
  }
  .aside {
    margin-right: auto;
  }
  .older {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    padding: 0;
    width: auto;
    cursor: default;
  }
  .older input {
    width: 4.5em;
  }
  .kept-h {
    margin: 12px 0 4px;
  }
  .kept {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .kept li {
    display: flex;
    gap: 10px;
    align-items: baseline;
    padding: 3px 6px;
  }
  .kn {
    font-weight: 600;
  }
  .kf,
  .kd {
    color: var(--muted);
  }
  .kd {
    margin-left: auto;
  }
</style>
