<script lang="ts">
  // The "?" next to the search box of Open recent and Recovery files: what
  // the box understands, with made-up examples. Click, or Enter, to show or
  // hide; Esc inside it hides it. The same search runs in both boxes.
  interface Props {
    /** "recovery" adds size: and says dates mean when the copy was kept. */
    where: "recent" | "recovery" | "sessions";
  }
  import { SESSION_SEARCH_EXTRA } from "./sessions";
  let { where }: Props = $props();
  let open = $state(false);
  const examples: { q: string; says: string }[] = $derived([
    { q: "turnout 2024", says: "both words must be in the name or folder" },
    { q: "roster OR ballots", says: "either one (| works too)" },
    { q: "turnout NOT draft", says: "without \"draft\" (-draft works too)" },
    { q: "turn*out 20?4", says: "* is any run of letters, ? is one letter" },
    { q: "\"precinct list\"", says: "that exact phrase" },
    { q: "ext:csv,tsv folder:elections", says: "file type and folder (name: too)" },
    where === "recovery" ? { q: "saved:>2026-12-01 size:>10mb", says: "kept after that day, and over 10 MB (B, KB, MB, GB)" } : { q: "opened:>2026-12-01", says: "opened after that day (also 7d, 2w, 3m back, and 12/1/2026)" },
    { q: "(roster OR ballots) NOT old", says: "brackets group" },
    ...(where === "sessions" ? SESSION_SEARCH_EXTRA.map((x) => ({ q: x.q, says: x.says })) : []),
  ]);
</script>

<span class="help">
  <button type="button" class="q" aria-label="Search help" aria-expanded={open} title="Search help: words, OR, NOT, * ?, ext:, folder:, dates. Click for examples." onclick={() => (open = !open)}>?</button>
  {#if open}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div class="tip" role="note" aria-label="Search examples" onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); open = false; } }}>
      <ul>
        {#each examples as x (x.q)}<li><code>{x.q}</code> {x.says}</li>{/each}
      </ul>
      <p>
        Capitals and accents never matter. OR, AND and NOT work only in capitals. Dates are local time; a plain date means that whole day, and with {where === "recovery" ? "a copy with no time" : "an old entry with no opened time"} a date never matches. If the search cannot be read, it is searched as plain words and a note says why.
      </p>
    </div>
  {/if}
</span>

<style>
  .help {
    position: relative;
    display: inline-flex;
  }
  .q {
    min-width: 28px;
    font-weight: 700;
  }
  .tip {
    position: absolute;
    right: 0;
    top: 100%;
    z-index: 5;
    width: min(520px, 80vw);
    margin-top: 4px;
    padding: 8px 12px;
    background: var(--panel, Canvas);
    color: inherit;
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.25);
    font-size: 0.9em;
  }
  ul {
    margin: 0 0 6px;
    padding-left: 18px;
  }
  p {
    margin: 0;
    color: var(--muted);
  }
  code {
    font-weight: 600;
  }
</style>
