<script lang="ts">
  // "Open as a new tab" on a report. The report stays as it is: the tab is added without switching to it.
  import { getContext, onDestroy } from "svelte";
  import { errorText } from "./backend";
  import { REPORT_HOST, type ReportAsk, type ReportHost } from "./report";

  interface Props {
    /** Names the tab: "voters (problems)". */
    what: string;
    ask: () => ReportAsk | Promise<ReportAsk>;
    /** What the name starts with, when not the shown tab's. */
    source?: string;
    disabled?: boolean;
  }
  let { what, ask, source, disabled = false }: Props = $props();
  const host = getContext<ReportHost | undefined>(REPORT_HOST);

  let busy = $state(false);
  let note = $state("");
  let problem = $state("");
  let running: ReportAsk | null = null;

  async function open(): Promise<void> {
    if (!host || busy) return;
    busy = true;
    note = problem = "";
    try {
      running = await ask();
      note = await host.open(what, running, source);
    } catch (e) {
      const m = errorText(e);
      problem = /cancel/i.test(m) ? "Stopped: no tab was made." : m;
    } finally {
      busy = false;
      running = null;
    }
  }
  function stop(): void {
    if (running) host?.stop(running);
  }
  onDestroy(stop);
</script>

<!-- Not disabled while working: it keeps the focus, so Escape still closes the screen. -->
<button type="button" class="report" {disabled} aria-busy={busy} title="Put this list in a new tab of its own, to sort, filter or save" onclick={() => void open()}>Open as a new tab</button>
{#if busy}<button type="button" onclick={stop}>Stop the new tab</button>{/if}
{#if note}<span class="made" role="status" data-testid="report-made">{note}</span>{/if}
{#if problem}<span class="made bad" role="alert">{problem}</span>{/if}

<style>
  .report {
    white-space: nowrap;
  }
  .made {
    /* After the screen's other buttons, on its own line. */
    order: 1;
    flex-basis: 100%;
    font-size: 12px;
    color: var(--muted);
    text-align: left;
  }
  .bad {
    color: var(--danger, #b00020);
  }
</style>
