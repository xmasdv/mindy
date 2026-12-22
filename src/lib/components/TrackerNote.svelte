<script lang="ts">
  import { tp } from "#lib/i18n";
  import Icon from "./Icon.svelte";

  interface Props {
    count: number;
    imagesShown: boolean;
  }

  let { count, imagesShown }: Props = $props();
</script>

{#if count > 0}
  <div class="tracker-note" role="status">
    <Icon name="info" size={14} />
    <span>{tp(imagesShown ? "reader.trackers.stillBlocked" : "reader.trackers.blocked", count)}</span>
  </div>
{/if}

<style>
  .tracker-note {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: var(--space-2) 0 0;
    padding: 5px 10px;
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
</style>
