<script lang="ts">
  import type { Snippet } from "svelte";
  // One settings row: label + help on the left, control on the right. Pass `for` to make the
  // whole row activate a control (switch) via a wrapping label. `stacked` puts a wide control
  // (the theme cards) under the text instead of squeezing the text into a narrow column.
  let { label, hint, interactive = false, stacked = false, children }: { label: string; hint?: string | Snippet; interactive?: boolean; stacked?: boolean; children: Snippet } = $props();
</script>

{#snippet help()}
  {#if typeof hint === "string"}<span class="shint">{hint}</span>{:else if hint}<span class="shint">{@render hint()}</span>{/if}
{/snippet}

{#if interactive}
  <label class="srow click">
    <span class="stext"><span class="slabel">{label}</span>{@render help()}</span>
    <span class="scontrol">{@render children()}</span>
  </label>
{:else}
  <div class={["srow", stacked && "stacked"]}>
    <span class="stext"><span class="slabel">{label}</span>{@render help()}</span>
    <span class="scontrol">{@render children()}</span>
  </div>
{/if}

<style>
  .srow {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-4);
  }
  /* Text keeps at least 12rem; when a wide control would squeeze it, the control drops under the text, right-aligned. */
  .srow:not(.stacked) > .stext {
    flex: 1 1 12rem;
  }
  .srow:not(.stacked) > .scontrol {
    margin-inline-start: auto;
  }
  .srow.stacked {
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-3);
  }
  .srow.click {
    cursor: pointer;
  }
  .stext {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .slabel {
    font-weight: 600;
  }
  .shint {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .scontrol {
    flex: none;
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
</style>
