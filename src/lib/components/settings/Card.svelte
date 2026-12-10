<script lang="ts">
  import type { Snippet } from "svelte";
  let { title, children }: { title?: string; children: Snippet } = $props();
</script>

{#if title}<h4 class="ctitle">{title}</h4>{/if}
<div class="card">{@render children()}</div>

<style>
  .ctitle {
    margin: var(--space-4) 0 var(--space-2);
    font-size: var(--text-sm);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
  }
  .card {
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--surface-base);
  }
  .card > :global(* + *) {
    border-top: 1px solid var(--border-subtle);
  }
</style>
