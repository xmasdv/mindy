<script lang="ts">
  import { t } from "#lib/i18n";
  import { fly } from "svelte/transition";
  import { toasts } from "#lib/toast.svelte";
  import Icon from "./Icon.svelte";
</script>

<div class="toasts" aria-live="polite" aria-relevant="additions">
  {#each toasts.items as toast (toast.id)}
    {#if toast.pill && toast.action}
      <!-- The undo pill of a send: one small action, no close button (closing it would not stop the send). -->
      <div class="pill" role="status" transition:fly={{ y: 8, duration: 160 }}>
        <span class="pill-msg">{toast.message}</span>
        <button class="pill-action" type="button" onclick={toast.action.run}>{toast.action.label}</button>
      </div>
    {:else}
      <div
        class={["toast", toast.kind]}
        role={toast.kind === "error" ? "alert" : "status"}
        transition:fly={{ y: 8, duration: 160 }}
      >
        <Icon name={toast.kind === "error" ? "alert" : toast.kind === "success" ? "check" : "mail"} size={16} />
        <span class="msg">{toast.message}</span>
        {#if toast.action}
          <button class="action" type="button" onclick={toast.action.run}>{toast.action.label}</button>
        {/if}
        <button class="close" type="button" aria-label={t("toast.dismiss")} onclick={() => toasts.dismiss(toast.id)}>
          <Icon name="x" size={14} />
        </button>
      </div>
    {/if}
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    bottom: var(--space-5);
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    z-index: 100;
    pointer-events: none;
    width: min(440px, calc(100vw - 32px));
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    padding: 10px 8px 10px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--status-info-border);
    background: var(--status-info-bg);
    color: var(--status-info);
    box-shadow: var(--overlay-shadow);
    font-size: var(--text-md);
  }
  .toast :global(svg) {
    margin-top: 1px;
  }
  .toast.error {
    border-color: var(--status-danger-border);
    color: var(--status-danger);
    background: var(--surface-overlay);
  }
  .toast.success :global(svg:first-child) {
    color: var(--status-success);
  }
  .msg {
    flex: 1;
    overflow-wrap: anywhere;
    color: var(--text-primary);
  }
  .action {
    flex: none;
    align-self: center;
    padding: 2px 10px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-link);
    font-weight: 600;
    font-size: var(--text-md);
  }
  .action:hover {
    background: var(--action-quiet-hover);
  }
  .action:focus-visible {
    outline: 2px solid var(--border-focus);
  }
  .close {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
  }
  .close:hover {
    background: var(--action-quiet-hover);
  }
  /* The undo pill of a send: small, centred, and its button is the only control. */
  .pill {
    pointer-events: auto;
    align-self: center;
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    padding: 4px 4px 4px 14px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-pill);
    background: var(--surface-overlay);
    color: var(--text-primary);
    box-shadow: var(--overlay-shadow);
    font-size: var(--text-md);
  }
  .pill-msg {
    white-space: nowrap;
  }
  .pill-action {
    padding: 4px 12px;
    border: 0;
    border-radius: var(--radius-pill);
    background: var(--action-quiet-hover);
    color: var(--text-link);
    font-weight: 600;
    font-size: var(--text-md);
  }
  .pill-action:hover {
    text-decoration: underline;
  }
  .pill-action:focus-visible {
    outline: 2px solid var(--border-focus);
  }
</style>
