<script lang="ts">
  // File > Sessions > Recent sessions: the newest 15 saved or opened
  // sessions, and a search of the rest (the same power search as Open
  // recent, plus has:<file name> and tabs:>5). Browsing never reads a session
  // file or touches the network: the list is the app's own, local only.
  // Enter or a double-click loads (to the preview; nothing opens without it).
  import { untrack } from "svelte";
  import { backend, type RecentSession, type RecentSessionList, type SessionQuery, type SessionTabName } from "./backend";
  import FormShell from "./FormShell.svelte";
  import RecentMenu from "./RecentMenu.svelte";
  import SearchHelp from "./SearchHelp.svelte";

  interface Props {
    /** Changes when the list may have: it is read again. */
    version: number;
    onLoad: (s: RecentSession) => void;
    onPin: (s: RecentSession, on: boolean) => Promise<void>;
    onRename: (s: RecentSession) => Promise<void>;
    onShow: (s: RecentSession) => Promise<void>;
    onRemove: (ids: string[]) => Promise<void>;
    onClear: () => void;
    onClose: () => void;
  }
  let { version, onLoad, onPin, onRename, onShow, onRemove, onClear, onClose }: Props = $props();
  /** Ticked sessions by id (for Remove from list). */
  let picked = $state<Set<string>>(new Set());
  let text = $state("");
  let when = $state<NonNullable<SessionQuery["when"]>>("");
  let found = $state<RecentSessionList | null>(null);
  let open = $state<Record<string, SessionTabName[]>>({});
  let list = $state<HTMLUListElement>();
  let search = $state<HTMLInputElement>();
  let menu = $state<{ x: number; y: number; r: RecentSession } | null>(null);
  let asked = 0;
  let waiting: Promise<void> = Promise.resolve();

  const items = $derived(found?.items ?? []);
  const filtered = $derived(!!(text.trim() || when));

  // As Open recent: numbered searches (the newest answer wins), ~120 ms wait while typing.
  $effect(() => {
    void version;
    const t = text;
    const query: SessionQuery = { text: t, when, today: new Date().setHours(0, 0, 0, 0), tz: -new Date().getTimezoneOffset() };
    const run = (): Promise<void> => {
      const mine = ++asked;
      return backend()
        .recentSessions({ ...query, seq: mine })
        .then((l) => {
          if (mine !== asked || l.seq !== mine) return;
          found = l;
          if (!l.total) picked = new Set();
        })
        .catch(() => {});
    };
    if (untrack(() => found) === null || !t.trim()) {
      waiting = run();
      return;
    }
    asked++;
    let release = (): void => {};
    waiting = new Promise<void>((res) => (release = res));
    const timer = setTimeout(() => void run().then(release), 120);
    return () => {
      clearTimeout(timer);
      release();
    };
  });

  const focused = (): string | undefined => (document.activeElement as HTMLElement | null)?.closest<HTMLElement>(".sess-list li")?.dataset.id;
  function toggle(r: RecentSession): void {
    const next = new Set(picked);
    if (!next.delete(r.id)) next.add(r.id);
    picked = next;
  }
  async function expand(r: RecentSession): Promise<void> {
    if (open[r.id]) {
      const { [r.id]: _gone, ...rest } = open;
      open = rest;
      return;
    }
    try {
      open = { ...open, [r.id]: await backend().recentSessionFiles(r.id) };
    } catch {
      open = { ...open, [r.id]: [] };
    }
  }
  /** The session to act on: the one with focus, or from the search box the first found. */
  async function target(): Promise<RecentSession | undefined> {
    const id = focused();
    if (document.activeElement === search) {
      await waiting;
      return found?.items[0];
    }
    return items.find((x) => x.id === id) ?? (picked.size === 1 ? items.find((x) => picked.has(x.id)) : undefined);
  }
  async function loadFocused(): Promise<void> {
    const r = await target();
    if (r) onLoad(r);
  }
  async function remove(ids: string[]): Promise<void> {
    if (!ids.length) return;
    await onRemove(ids);
    const next = new Set(picked);
    for (const id of ids) next.delete(id);
    picked = next;
    search?.focus();
  }
  function keys(e: KeyboardEvent): void {
    if (e.key === "Delete") {
      e.preventDefault();
      const id = focused();
      void remove(picked.size ? [...picked] : id ? [id] : []);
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
  function entries(r: RecentSession): { label: string; run: () => void }[] {
    const ticked = picked.has(r.id) && picked.size > 1;
    return [
      { label: "Open", run: () => onLoad(r) },
      { label: r.pinned ? "Unpin" : "Pin to top", run: () => void onPin(r, !r.pinned) },
      { label: "Rename…", run: () => void onRename(r) },
      { label: "Show in folder", run: () => void onShow(r) },
      { label: ticked ? `Remove ${picked.size} ticked from list` : "Remove from list", run: () => void remove(ticked ? [...picked] : [r.id]) },
      { label: "Forget all sessions…", run: onClear },
    ];
  }
  const when_ = (r: RecentSession): string => {
    const t = r.opened ?? r.saved;
    return t ? new Date(t).toLocaleDateString() : "";
  };
</script>

<FormShell title="Recent sessions" wide {onClose} onEnter={() => void loadFocused()}>
  <p class="note">Double-click a session (or press Enter) to see what it holds; nothing opens until you press Open there. Browsing never reads a session file. Up and Down move; Delete takes a session off the list. Removing never deletes a session file.</p>
  <div class="row">
    <input type="text" class="sess-search" aria-label="Search recent sessions" placeholder="Search by name, folder, has:file or tabs:>5 (? for syntax)" autocomplete="off" spellcheck="false" bind:this={search} bind:value={text} onkeydown={(e) => { if (e.key === "ArrowDown") { e.preventDefault(); list?.querySelector("input")?.focus(); } }} />
    <SearchHelp where="sessions" />
    <select aria-label="Last opened or saved" bind:value={when}>
      <option value="">Any time</option>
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
        No recent sessions yet. Sessions you save or open show here.
      {:else if !found.matched}
        No recent session matches.
      {:else if found.matched > items.length}
        {filtered ? `${found.matched - items.length} more, keep typing.` : `${items.length} of ${found.total}, type to search the rest.`}
      {:else}
        {found.matched} {found.matched === 1 ? "session" : "sessions"}.
      {/if}
      {#if picked.size}{picked.size} ticked.{/if}
    </p>
  {/if}
  {#if items.length}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <ul class="sess-list" aria-label="Recent sessions" bind:this={list} onkeydown={keys}>
      {#each items as r (r.id)}
        <li data-id={r.id} oncontextmenu={(e) => { e.preventDefault(); menu = { x: e.clientX, y: e.clientY, r }; }}>
          <label title={r.folder ? `${r.folder}\\${r.name}` : r.name} ondblclick={() => onLoad(r)}>
            <input type="checkbox" checked={picked.has(r.id)} onchange={() => toggle(r)} />
            {#if r.pinned}<span class="pin" title="Pinned">★</span>{/if}
            <span class="name">{r.name}</span>
            <span class="folder">{r.folder}</span>
            <span class="count-tabs">{r.tabs} {r.tabs === 1 ? "tab" : "tabs"}</span>
            {#if r.missing}<span class="flag">missing</span>{/if}
            {#if r.network}<span class="flag">network</span>{/if}
            <span class="date">{when_(r)}</span>
          </label>
          <button type="button" class="more" aria-expanded={!!open[r.id]} aria-label={`Files in ${r.name}`} onclick={() => void expand(r)}>{open[r.id] ? "▾" : "▸"}</button>
          <div class="first">
            {#if open[r.id]}
              {#each open[r.id]! as f, i (i)}<span class="file">{f.name}{f.folder ? ` (${f.folder})` : ""}</span>{/each}
            {:else}
              {r.files.slice(0, 3).map((f) => f.name).join(", ")}{r.tabs > 3 ? `, and ${r.tabs - 3} more` : ""}
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
  {#if menu}
    <RecentMenu x={menu.x} y={menu.y} entries={entries(menu.r)} onClose={() => (menu = null)} />
  {/if}
  {#snippet buttons()}
    <button type="button" class="aside" disabled={!found?.total} onclick={onClear}>Forget all…</button>
    <button type="button" disabled={picked.size === 0} onclick={() => void remove([...picked])}>Remove from list</button>
    <button type="button" onclick={onClose}>Cancel</button>
    <button type="button" class="primary" onclick={() => void loadFocused()}>Open…</button>
  {/snippet}
</FormShell>

<style>
  .note {
    margin: 0 0 8px;
    color: var(--muted);
  }
  .sess-search {
    flex: 1;
    min-width: 200px;
  }
  .aside {
    margin-right: auto;
  }
  .sess-list {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 60vh;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    padding-right: 6px;
  }
  label {
    display: flex;
    flex: 1;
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
  .count-tabs,
  .date {
    font-size: 0.85em;
    color: var(--muted);
    white-space: nowrap;
  }
  .flag,
  .pin {
    font-size: 0.85em;
    color: var(--accent);
  }
  .first {
    flex-basis: 100%;
    padding: 0 10px 6px 36px;
    color: var(--muted);
    font-size: 0.9em;
  }
  .file {
    display: block;
  }
</style>
