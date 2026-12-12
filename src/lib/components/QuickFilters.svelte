<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import { tr } from "#lib/locale.svelte";
  import { QUICK_FILTERS, type QuickFilter } from "#lib/list-actions";

  const label = (f: QuickFilter) =>
    f === "all" ? tr("All", "Todos") : f === "unread" ? tr("Unread", "No leídos") : f === "flagged" ? tr("Flagged", "Destacados") : tr("With attachments", "Con adjuntos");
</script>

<div class="filters" role="group" aria-label={tr("Quick filters", "Filtros rápidos")}>
  {#each QUICK_FILTERS as f (f)}
    <button type="button" class={["chip", mail.selection.quickFilter === f && "on"]} aria-pressed={mail.selection.quickFilter === f} onclick={() => mail.setQuickFilter(f)}>
      {label(f)}
    </button>
  {/each}
</div>

<style>
  .filters {
    display: flex;
    flex: none;
    margin: 0 var(--space-3) var(--space-2);
    height: 28px;
    padding: 2px;
    gap: 2px;
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
  }
  .chip {
    flex: 1 1 auto;
    min-width: 0;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    transition:
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
  }
  .chip:hover {
    background: var(--action-quiet-hover);
    color: var(--text-primary);
  }
  .chip.on {
    background: var(--surface-raised);
    box-shadow: 0 0 0 1px var(--border-default);
    color: var(--text-primary);
    font-weight: 600;
  }
</style>
