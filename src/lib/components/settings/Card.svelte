<script lang="ts">
  import type { Snippet } from "svelte";
  import SectionHeader from "./SectionHeader.svelte";
  let { title, children }: { title?: string; children: Snippet } = $props();
</script>

{#if title}<SectionHeader {title} />{/if}
<div class="card settings-card">{@render children()}</div>

<style>
  .card {
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-card);
    background: var(--surface-raised);
    box-shadow: var(--card-shadow);
    overflow: hidden;
  }
  :global(.settings-card) + .card {
    margin-top: var(--space-4);
  }
  .card > :global(* + *) {
    border-top: 1px solid var(--border-subtle);
  }
</style>
