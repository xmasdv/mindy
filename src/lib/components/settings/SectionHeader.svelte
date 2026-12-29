<script lang="ts">
  // The one heading of a Settings section (above a card or a list), with optional help and actions.
  // Leave `title` out when it would only repeat the page name.
  import type { Snippet } from "svelte";
  let { title, hint, actions }: { title?: string; hint?: string; actions?: Snippet } = $props();
</script>

<div class="section-head">
  <div class="section-text">
    {#if title}<h4 class="section-title">{title}</h4>{/if}
    {#if hint}<p class="section-hint">{hint}</p>{/if}
  </div>
  {#if actions}<span class="section-actions">{@render actions()}</span>{/if}
</div>

<style>
  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    margin: var(--space-6) 0 var(--space-2);
  }
  .section-head:first-child {
    margin-top: 0;
  }
  .section-text {
    min-width: 0;
  }
  .section-title {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
    overflow-wrap: anywhere;
  }
  .section-hint {
    margin: 0;
    font-size: var(--text-sm);
    line-height: 1.45;
    color: var(--text-secondary);
  }
  .section-title + .section-hint {
    margin-top: 2px;
  }
  .section-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex: none;
  }
</style>
