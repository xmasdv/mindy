<script lang="ts">
  import { t } from "#lib/i18n";
  import { labelFor } from "#lib/sender-state";
  import type { SenderState } from "#lib/types";
  import Icon from "./Icon.svelte";

  interface Props {
    state: SenderState | null | undefined;
    /** Defensive guard: never show any sender authenticity indicator in Junk. */
    inJunk?: boolean;
    /**
     * Placement filter:
     * - "inline": renders compact inline markers next to the sender (verified check, via label)
     * - "banner": renders full-width calm warning banners below the sender line (unverified, spoofed)
     * - "all": renders whichever representation applies to `state`
     */
    mode?: "inline" | "banner" | "all";
  }

  let { state: senderState, inJunk = false, mode = "all" }: Props = $props();

  const view = $derived(labelFor(senderState, inJunk));
  const showInline = $derived(mode === "all" || mode === "inline");
  const showBanner = $derived(mode === "all" || mode === "banner");
</script>

{#if view}
  {#if view.kind === "verified" && showInline}
    {@const tip = t(view.key, view.params)}
    <span class="sender-verified" title={tip} role="img" aria-label={tip}>
      <Icon name="check" size={13} />
    </span>
  {:else if view.kind === "via" && showInline}
    <span class="sender-via" title={t(view.tooltipKey, view.tooltipParams)}>{t(view.key, view.params)}</span>
  {:else if view.kind === "unverified" && showBanner}
    <div class="sender-banner sender-warning" role="status">
      <Icon name="alert" size={14} />
      <span>{t(view.key, view.params)}</span>
    </div>
  {:else if view.kind === "spoofed" && showBanner}
    <div class="sender-banner sender-spoofed" role="alert">
      <Icon name="alert" size={14} />
      <span>{t(view.key, view.params)}</span>
    </div>
  {/if}
{/if}

<style>
  .sender-verified {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--status-success-bg);
    color: var(--status-success);
    vertical-align: middle;
  }
  .sender-via {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    background: var(--surface-sunken);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
    line-height: 1.4;
  }
  .sender-banner {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-2);
    padding: 6px 10px;
    border-radius: var(--radius-md);
    font-size: var(--text-sm);
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .sender-warning {
    background: var(--status-warning-bg);
    border: 1px solid color-mix(in srgb, var(--status-warning) 30%, transparent);
    color: var(--status-warning);
  }
  .sender-spoofed {
    background: var(--status-danger-bg);
    border: 1px solid var(--status-danger-border);
    color: var(--status-danger);
    font-weight: 500;
  }
</style>
