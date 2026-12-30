<script lang="ts">
  import { openExternal } from "#lib/api";
  import Icon from "../Icon.svelte";
  // A settings row that is itself a link to a web page, opened in the browser.
  let { label, value, url, disabled = false }: { label: string; value?: string; url: string; disabled?: boolean } = $props();
</script>

<button class="link settings-link" type="button" {disabled} onclick={() => void openExternal(url)}>
  <span class="label">{label}</span>
  {#if value}<span class="value">{value}</span>{/if}
  <span class="ico" aria-hidden="true"><Icon name="external" size={14} /></span>
</button>

<style>
  .link {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    min-height: 44px;
    padding: 8px 16px;
    border: 0;
    background: transparent;
    color: var(--text-primary);
    font-size: var(--text-md);
    font-weight: 500;
    text-align: start;
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease);
  }
  :global(.settings-link) + .link {
    border-top: 1px solid var(--border-subtle);
  }
  .link:hover:not(:disabled) {
    background: var(--selection-hover);
  }
  .link:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: -2px;
  }
  .link:disabled {
    color: var(--text-disabled);
    cursor: default;
  }
  .label {
    flex: 1;
    min-width: 0;
  }
  .value {
    font-size: var(--text-sm);
    font-weight: 400;
    color: var(--text-secondary);
  }
  .ico {
    display: grid;
    flex: none;
    color: var(--text-secondary);
  }
</style>
