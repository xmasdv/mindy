<script lang="ts">
  import { t } from "#lib/i18n";
  import { subscriptionsUi } from "#lib/stores/subscriptions.svelte";
  import Modal from "./Modal.svelte";

  const uid = $props.id();
  const prompt = $derived(subscriptionsUi.unsubscribePrompt);
</script>

{#if prompt}
  <Modal
    role="alertdialog"
    labelledby="{uid}-title"
    describedby="{uid}-message"
    width="440px"
    onrequestclose={() => subscriptionsUi.cancelUnsubscribe()}
  >
    <div class="dialog">
      {#if prompt.mode === "oneClick"}
        <h2 id="{uid}-title">{t("subscriptions.oneClickTitle", { sender: prompt.senderLabel })}</h2>
        <div class="body" id="{uid}-message">
          <p>{t("subscriptions.oneClickBody", { host: prompt.host })}</p>
          <div class="host-pill" data-testid="unsubscribe-host">{prompt.host}</div>
        </div>
        <div class="actions">
          <!-- svelte-ignore a11y_autofocus -- confirmation opens on safe default (Cancel) -->
          <button
            class="btn"
            type="button"
            disabled={prompt.busy}
            onclick={() => subscriptionsUi.cancelUnsubscribe()}
            autofocus
          >
            {t("common.cancel")}
          </button>
          <button
            class="btn primary"
            type="button"
            disabled={prompt.busy}
            onclick={() => void subscriptionsUi.confirmUnsubscribe()}
          >
            {#if prompt.busy}<span class="spinner"></span>{/if}
            {prompt.busy ? t("subscriptions.unsubscribing") : t("subscriptions.oneClickConfirm")}
          </button>
        </div>
      {:else}
        <h2 id="{uid}-title">{t("subscriptions.httpsConfirmTitle")}</h2>
        <div class="body" id="{uid}-message">
          <p>{t("subscriptions.httpsConfirmBody", { host: prompt.host })}</p>
          <div class="host-pill" data-testid="unsubscribe-host">{prompt.host}</div>
          {#if prompt.note === "junk"}
            <p class="warn-note">{t("subscriptions.httpsJunkNote")}</p>
          {:else if prompt.note === "unverified"}
            <p class="warn-note">{t("subscriptions.httpsUnverifiedNote")}</p>
          {/if}
          {#if prompt.reason}
            <p class="warn-note">{t("linkWarning.title")}</p>
          {/if}
        </div>
        <div class="actions">
          <!-- svelte-ignore a11y_autofocus -- confirmation opens on safe default (Cancel) -->
          <button
            class="btn"
            type="button"
            onclick={() => subscriptionsUi.cancelUnsubscribe()}
            autofocus
          >
            {t("common.cancel")}
          </button>
          <button
            class={["btn", prompt.reason ? "danger" : "primary"]}
            type="button"
            onclick={() => void subscriptionsUi.confirmUnsubscribe()}
          >
            {t("subscriptions.openPage")}
          </button>
        </div>
      {/if}
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    display: flex;
    flex-direction: column;
    padding: var(--space-5) var(--space-6) var(--space-4);
  }
  h2 {
    margin: 0 0 var(--space-2);
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-bottom: var(--space-5);
  }
  p {
    margin: 0;
    color: var(--text-secondary);
    line-height: 1.5;
  }
  .host-pill {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface-subtle);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    word-break: break-all;
  }
  .warn-note {
    font-size: var(--text-sm);
    color: var(--danger-text, var(--danger));
    background: var(--danger-soft, transparent);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
