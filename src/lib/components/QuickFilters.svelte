<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import { t } from "#lib/i18n";
  import { QUICK_FILTERS, type QuickFilter } from "#lib/list-actions";

  const label = (f: QuickFilter) =>
    f === "all" ? t("quickFilter.all") : f === "unread" ? t("unified.title.unseen") : f === "flagged" ? t("unified.title.flagged") : t("common.withAttachments");
</script>

<div class="filters" role="group" aria-label={t("quickFilter.group")}>
  {#each QUICK_FILTERS as f (f)}
    <button type="button" class={["chip", mail.selection.quickFilter === f && "on"]} aria-pressed={mail.selection.quickFilter === f} onclick={() => mail.setQuickFilter(f)}>
      {label(f)}
    </button>
  {/each}
</div>

<style>
  .filters {
    display: flex;
    align-items: center;
    flex: none;
    gap: 4px;
    margin: 0 var(--space-3) var(--space-2);
    padding: 2px 0;
  }
  .chip {
    flex: 0 1 auto;
    min-width: 0;
    height: 26px;
    padding: 0 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    font-weight: 500;
    line-height: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    transition:
      background-color var(--dur-fast) var(--ease),
      border-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease),
      box-shadow var(--dur-fast) var(--ease);
  }
  .chip:hover {
    background: var(--action-quiet-hover);
    color: var(--text-primary);
  }
  .chip.on {
    background: var(--selection-rest);
    border-color: var(--border-subtle);
    color: var(--text-link);
    font-weight: 600;
  }
  .chip.on:hover {
    background: var(--selection-active);
    color: var(--text-link);
  }
  .chip:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: 1px;
  }
</style>
