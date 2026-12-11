<script lang="ts">
  // The right-click menu of a recent file (also Shift+F10 or the Menu key).
  interface Props {
    x: number;
    y: number;
    entries: { label: string; run: () => void }[];
    onClose: () => void;
  }
  let { x, y, entries, onClose }: Props = $props();
  let box: HTMLDivElement;
  const from = document.activeElement as HTMLElement | null;

  $effect(() => box.querySelector("button")?.focus());
  function close(): void {
    onClose();
    from?.focus();
  }
  function keys(e: KeyboardEvent): void {
    e.stopPropagation();
    const items = [...box.querySelectorAll<HTMLButtonElement>("button")];
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "Escape" || e.key === "Tab") {
      e.preventDefault();
      close();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]?.focus();
    }
  }
</script>

<svelte:window onpointerdown={(e) => { if (!box.contains(e.target as Node)) onClose(); }} />

<div class="recent-menu" role="menu" tabindex="-1" aria-label="Recent file" bind:this={box} onkeydown={keys} style:left="{Math.min(x, window.innerWidth - 240)}px" style:top="{Math.min(y, window.innerHeight - 120)}px">
  {#each entries as m (m.label)}
    <button type="button" role="menuitem" onclick={() => { close(); m.run(); }}>{m.label}</button>
  {/each}
</div>

<style>
  .recent-menu {
    position: fixed;
    z-index: 50;
    display: flex;
    flex-direction: column;
    min-width: 220px;
    padding: 4px;
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.3);
  }
  .recent-menu button {
    text-align: left;
    font: inherit;
    padding: 5px 10px;
    border: 0;
    border-radius: 4px;
    background: none;
    color: var(--text);
    cursor: pointer;
  }
  .recent-menu button:hover,
  .recent-menu button:focus {
    background: var(--bg);
  }
</style>
