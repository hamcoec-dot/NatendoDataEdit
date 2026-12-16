<script lang="ts">
  // Save session: a name and Save. A session keeps which files are open and
  // how each tab looks, never the data. "More options" holds the rare choices.
  import FormShell from "./FormShell.svelte";

  interface Props {
    /** A name to start with. */
    name: string;
    layoutOnly: boolean;
    updateOnQuit: boolean;
    /** Save with this name, or (name null) somewhere else with the system's Save box. Returns a message to show under the box, or "" when done. */
    onSave: (o: { name: string | null; layoutOnly: boolean; updateOnQuit: boolean }) => Promise<string>;
    onClose: () => void;
  }
  let { name: n0, layoutOnly: lo, updateOnQuit: uq, onSave, onClose }: Props = $props();
  // svelte-ignore state_referenced_locally
  let name = $state(n0);
  // svelte-ignore state_referenced_locally
  let layoutOnly = $state(lo);
  // svelte-ignore state_referenced_locally
  let updateOnQuit = $state(uq);
  let error = $state("");
  let busy = $state(false);

  async function go(where: "named" | "elsewhere"): Promise<void> {
    if (busy) return;
    error = "";
    if (where === "named" && !name.trim()) {
      error = "Give the session a name.";
      return;
    }
    busy = true;
    try {
      error = await onSave({ name: where === "named" ? name.trim() : null, layoutOnly, updateOnQuit });
    } finally {
      busy = false;
    }
  }
</script>

<FormShell title="Save session" {onClose} onEnter={() => void go("named")}>
  <p class="note">Keeps which files are open and how each tab looks, not the data. Saved in Documents\Natendo Sessions.</p>
  <label class="name">Name <input type="text" aria-label="Session name" autocomplete="off" spellcheck="false" bind:value={name} /></label>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <details>
    <summary>More options</summary>
    <label class="tick">
      <input type="checkbox" bind:checked={layoutOnly} />
      <span>Leave out filters and rules (layout only)</span>
    </label>
    <p class="help">For sessions you share: no typed filter text or column titles are kept.</p>
    <label class="tick">
      <input type="checkbox" bind:checked={updateOnQuit} />
      <span>Update this session when I quit</span>
    </label>
    <p class="help">Tabs you close are left out next time.</p>
    <button type="button" disabled={busy} onclick={() => void go("elsewhere")}>Save somewhere else…</button>
  </details>
  {#snippet buttons()}
    <button type="button" onclick={onClose}>Cancel</button>
    <button type="button" class="primary" data-enter disabled={busy} onclick={() => void go("named")}>Save</button>
  {/snippet}
</FormShell>

<style>
  .note {
    margin: 0 0 10px;
    color: var(--muted);
  }
  .name {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .name input {
    flex: 1;
  }
  .error {
    margin: 6px 0 0;
    color: var(--danger, #b3261e);
  }
  details {
    margin-top: 12px;
  }
  summary {
    cursor: pointer;
  }
  .tick {
    display: flex;
    gap: 8px;
    align-items: baseline;
    margin-top: 6px;
  }
  .help {
    margin: 0 0 6px 26px;
    color: var(--muted);
    font-size: 0.9em;
  }
</style>
