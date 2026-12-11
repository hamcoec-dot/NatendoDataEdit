<script lang="ts">
  // File > Open recent: the newest 15 files, and a search of the rest. Tick
  // a few and Open puts each in its own tab; a double-click opens one at
  // once; a middle-click opens one in a new tab and keeps the list open, so
  // several middle-clicks open several files. What is typed stays here and
  // in the search call: it is never logged or saved.
  import { untrack } from "svelte";
  import { backend } from "./backend";
  import FormShell from "./FormShell.svelte";
  import RecentMenu from "./RecentMenu.svelte";
  import SearchHelp from "./SearchHelp.svelte";
  import type { RecentItem, RecentList, RecentQuery } from "./views";

  interface Props {
    /** Changes when the list may have: it is read again. */
    version: number;
    /** The documents open in tabs (a file is open when its open_doc is one). */
    openDocs: Set<number>;
    onOpen: (items: RecentItem[]) => void;
    /** Middle-click: open this one, and leave the list open. */
    onOpenKeep: (item: RecentItem) => void;
    onRemove: (ids: string[]) => Promise<void>;
    onClear: () => void;
    onClose: () => void;
  }
  let { version, openDocs, onOpen, onOpenKeep, onRemove, onClear, onClose }: Props = $props();
  /** Ticked files by id: they stay ticked while a search hides them. */
  let picked = $state<Map<string, RecentItem>>(new Map());
  let text = $state("");
  let ext = $state("");
  let when = $state<NonNullable<RecentQuery["when"]>>("");
  let found = $state<RecentList | null>(null);
  let list = $state<HTMLUListElement>();
  let search = $state<HTMLInputElement>();
  let menu = $state<{ x: number; y: number; r: RecentItem } | null>(null);
  let asked = 0;
  let waiting: Promise<void> = Promise.resolve();

  const items = $derived(found?.items ?? []);
  const filtered = $derived(!!(text.trim() || ext || when));

  // Each search has a number and only the newest answer is used. Typing
  // waits a moment (~120 ms) so a fast typist sends fewer searches; the
  // first search (the newest 15) and the dropdowns go at once.
  $effect(() => {
    void version;
    const t = text;
    const query: RecentQuery = { text: t, ext, when, today: new Date().setHours(0, 0, 0, 0), tz: -new Date().getTimezoneOffset() };
    const run = (): Promise<void> => {
      const mine = ++asked;
      return backend()
        .recentFiles({ ...query, seq: mine })
        .then((l) => {
          if (mine !== asked || l.seq !== mine) return;
          found = l;
          if (!l.total) picked = new Map();
        })
        .catch(() => {});
    };
    if (untrack(() => found) === null || !t.trim()) {
      waiting = run();
      return;
    }
    // Replies to older searches are dropped; Enter waits for this one, so it opens what the typed text found.
    asked++;
    let release = (): void => {};
    waiting = new Promise<void>((res) => (release = res));
    const timer = setTimeout(() => void run().then(release), 120);
    return () => {
      clearTimeout(timer);
      release();
    };
  });

  const isOpen = (r: RecentItem) => r.open_doc != null && openDocs.has(r.open_doc);
  function toggle(r: RecentItem): void {
    const next = new Map(picked);
    if (!next.delete(r.id)) next.set(r.id, r);
    picked = next;
  }
  const focused = (): string | undefined => (document.activeElement as HTMLElement | null)?.closest<HTMLElement>(".recent-list li")?.dataset.id;
  /** Open what is ticked; with nothing ticked, the file that has focus, or
   *  from the search box the first found. */
  async function openPicked(): Promise<void> {
    if (picked.size) return onOpen([...picked.values()]);
    const id = focused();
    const fromSearch = document.activeElement === search;
    await waiting;
    const r = fromSearch ? found?.items[0] : items.find((x) => x.id === id);
    if (r) onOpen([r]);
  }
  async function remove(ids: string[]): Promise<void> {
    if (!ids.length) return;
    await onRemove(ids);
    const next = new Map(picked);
    for (const id of ids) next.delete(id);
    picked = next;
    search?.focus();
  }
  /** Up and Down move between files, Home and End to the first and last;
   *  Delete takes the ticked files (or this one) off the list. */
  function keys(e: KeyboardEvent): void {
    if (e.key === "Delete") {
      e.preventDefault();
      const id = focused();
      void remove(picked.size ? [...picked.keys()] : id ? [id] : []);
      return;
    }
    const boxes = [...(list?.querySelectorAll<HTMLInputElement>("input[type=checkbox]") ?? [])];
    const at = boxes.indexOf(document.activeElement as HTMLInputElement);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: boxes.length - 1 }[e.key];
    if (to === undefined || !boxes.length) return;
    e.preventDefault();
    if (to < 0) return search?.focus();
    const box = boxes[Math.min(boxes.length - 1, to)]!;
    box.focus();
    box.scrollIntoView({ block: "nearest" });
  }
  function middle(e: MouseEvent, r: RecentItem): void {
    if (e.button !== 1) return;
    e.preventDefault();
    onOpenKeep(r);
  }
  function entries(r: RecentItem): { label: string; run: () => void }[] {
    const ticked = picked.has(r.id) && picked.size > 1;
    return [
      { label: "Open", run: () => onOpen([r]) },
      { label: ticked ? `Remove ${picked.size} ticked from list` : "Remove from list", run: () => void remove(ticked ? [...picked.keys()] : [r.id]) },
      { label: "Clear recent files…", run: onClear },
    ];
  }
</script>

<FormShell title="Open recent" wide {onClose} onEnter={() => void openPicked()}>
  <p class="note">Tick the files to open (each gets its own tab), double-click one, or middle-click files to open each in a new tab while this list stays open. Up and Down move; Enter opens; Delete takes a file off the list. Removing or clearing never touches a file, or Windows' own list of recent files.</p>
  <div class="row">
    <input type="text" class="recent-search" aria-label="Search recent files" placeholder="Search by name or folder (? for syntax)" autocomplete="off" spellcheck="false" bind:this={search} bind:value={text} onkeydown={(e) => { if (e.key === "ArrowDown") { e.preventDefault(); list?.querySelector("input")?.focus(); } }} />
    <SearchHelp where="recent" />
    <select aria-label="File type" bind:value={ext}>
      <option value="">Any type</option>
      {#each found?.types ?? [] as t (t)}<option value={t}>.{t}</option>{/each}
    </select>
    <select aria-label="Last opened" bind:value={when}>
      <option value="">Opened any time</option>
      <option value="today">Today</option>
      <option value="week">Last 7 days</option>
      <option value="month">Last 30 days</option>
      <option value="older">Older</option>
    </select>
  </div>
  {#if found?.hint}<p class="note qhint" role="status">{found.hint}</p>{/if}
  {#if found}
    <p class="note count" role="status">
      {#if !found.total}
        No recent files yet. Files you open show here (private files never do).
      {:else if !found.matched}
        No recent file matches.
      {:else if found.matched > items.length}
        {filtered ? `${found.matched - items.length} more, keep typing.` : `${items.length} of ${found.total}, type to search the rest.`}
      {:else}
        {found.matched} {found.matched === 1 ? "file" : "files"}.
      {/if}
      {#if picked.size}{picked.size} ticked.{/if}
    </p>
  {/if}
  {#if items.length}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <ul class="recent-list" aria-label="Recent files" bind:this={list} onkeydown={keys}>
      {#each items as r (r.id)}
        <li data-id={r.id} oncontextmenu={(e) => { e.preventDefault(); menu = { x: e.clientX, y: e.clientY, r }; }}>
          <!-- Middle-click: mousedown is stopped so the browser does not start its scroll mode (the tick box and Open do the same from the keyboard). -->
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <label title={r.folder ? `${r.folder}\\${r.name}` : r.name} ondblclick={() => onOpen([r])} onmousedown={(e) => { if (e.button === 1) e.preventDefault(); }} onauxclick={(e) => middle(e, r)}>
            <input type="checkbox" checked={picked.has(r.id)} onchange={() => toggle(r)} />
            <span class="name">{r.name}</span>
            <span class="folder">{r.folder}</span>
            {#if isOpen(r)}<span class="open">open</span>{/if}
            {#if r.opened}<span class="date">{new Date(r.opened).toLocaleDateString()}</span>{/if}
          </label>
        </li>
      {/each}
    </ul>
  {/if}
  {#if menu}
    <RecentMenu x={menu.x} y={menu.y} entries={entries(menu.r)} onClose={() => (menu = null)} />
  {/if}
  {#snippet buttons()}
    <button type="button" class="aside" disabled={!found?.total} onclick={onClear}>Clear recent files…</button>
    <button type="button" disabled={picked.size === 0} onclick={() => void remove([...picked.keys()])}>Remove from list</button>
    <button type="button" onclick={onClose}>Cancel</button>
    <button type="button" class="primary" disabled={picked.size === 0} onclick={() => void openPicked()}>
      Open{picked.size > 1 ? ` ${picked.size} files` : ""}
    </button>
  {/snippet}
</FormShell>

<style>
  .note {
    margin: 0 0 8px;
    color: var(--muted);
  }
  .recent-search {
    flex: 1;
    min-width: 200px;
  }
  .aside {
    margin-right: auto;
  }
  .date {
    margin-left: auto;
    font-size: 0.85em;
    color: var(--muted);
    white-space: nowrap;
  }
  .recent-list {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 60vh;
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
    padding: 6px 10px;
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
  .open {
    font-size: 0.85em;
    color: var(--accent);
  }
</style>
