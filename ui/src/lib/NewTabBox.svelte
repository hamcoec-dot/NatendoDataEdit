<script lang="ts">
  // The "Put the result in a new tab" tick box the commands that would change
  // this tab share. Off to start.
  let { checked = $bindable(false) }: { checked?: boolean } = $props();
</script>

<label class="row"><input type="checkbox" bind:checked data-testid="new-tab" /> Put the result in a new tab</label>
{#if checked}
  <p class="note">This tab stays as it is. The same rows are used as without this tick: rows hidden by a filter or by hand are treated the same, and stay hidden in the new tab.</p>
{/if}
