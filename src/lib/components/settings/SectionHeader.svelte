<script lang="ts">
  // The one heading of a Settings section (above a card or a list), with optional actions on its right.
  import type { Snippet } from "svelte";
  let { title, actions }: { title: string; actions?: Snippet } = $props();
</script>

<div class="section-head">
  <h4 class="section-title">{title}</h4>
  {#if actions}<span class="section-actions">{@render actions()}</span>{/if}
</div>

<style>
  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    min-height: 30px;
    margin: var(--space-5) 0 var(--space-2);
  }
  .section-head:first-child {
    margin-top: 0;
  }
  .section-title {
    margin: 0;
    font-size: var(--text-xs);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-secondary);
    overflow-wrap: anywhere;
  }
  .section-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex: none;
  }
  .section-actions :global(.btn) {
    min-height: 30px;
    padding: 0 10px;
    gap: 6px;
    font-size: var(--text-sm);
  }
</style>
