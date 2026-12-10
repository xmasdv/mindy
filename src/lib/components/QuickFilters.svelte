<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import { tr } from "#lib/locale.svelte";
  import { QUICK_FILTERS, type QuickFilter } from "#lib/list-actions";

  const label = (f: QuickFilter) =>
    f === "all" ? tr("All", "Todos") : f === "unread" ? tr("Unread", "No leídos") : f === "flagged" ? tr("Flagged", "Destacados") : tr("With attachments", "Con adjuntos");
</script>

<div class="filters" role="group" aria-label={tr("Quick filters", "Filtros rápidos")}>
  {#each QUICK_FILTERS as f (f)}
    <button type="button" class={["chip", mail.quickFilter === f && "on"]} aria-pressed={mail.quickFilter === f} onclick={() => mail.setQuickFilter(f)}>
      {label(f)}
    </button>
  {/each}
</div>

<style>
  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    padding: 0 var(--space-3) var(--space-2);
  }
  .chip {
    padding: 2px 10px;
    min-height: 24px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    transition:
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease),
      border-color var(--dur-fast) var(--ease);
  }
  .chip:hover {
    background: var(--selection-hover);
    color: var(--text-primary);
  }
  .chip.on {
    border-color: var(--selection-edge);
    background: var(--selection-active);
    color: var(--text-primary);
    font-weight: 600;
  }
</style>
