<script lang="ts">
  import { t } from "#lib/i18n";
  import type { ComposeController } from "#lib/compose-controller.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Modal from "./Modal.svelte";

  // The confirmations of either composer: discard, a save that failed on close, a send that may duplicate, and forgotten attachments.
  const uid = $props.id();
  let { c }: { c: ComposeController } = $props();
</script>

{#if c.confirm === "discard"}
  <ConfirmDialog
    title={c.hasDraft ? t("compose.dialog.discardDraftTitle") : t("compose.dialog.discardMessageTitle")}
    message={c.hasDraft
      ? t("compose.dialog.discardDraftMessage")
      : t("compose.dialog.discardMessageMessage")}
    confirmLabel={t("common.discard")}
    danger
    onconfirm={() => void c.discard()}
    oncancel={() => (c.confirm = null)}
  />
{:else if c.confirm === "unsaved"}
  <ConfirmDialog
    title={t("compose.dialog.unsavedTitle")}
    message={t("compose.dialog.unsavedMessage", { error: c.draftError ?? "" })}
    confirmLabel={t("compose.dialog.discardChanges")}
    danger
    onconfirm={() => c.discardUnsaved()}
    oncancel={() => (c.confirm = null)}
  />
{/if}

{#if c.confirmRetry}
  <ConfirmDialog
    title={t("compose.dialog.retryTitle")}
    message={t("compose.dialog.retryMessage")}
    confirmLabel={t("compose.dialog.retryConfirm")}
    danger
    onconfirm={() => c.retrySend()}
    oncancel={() => (c.confirmRetry = false)}
  />
{/if}

{#if c.confirmAttachment}
  <Modal
    role="alertdialog"
    labelledby="{uid}-attach-title"
    describedby="{uid}-attach-message"
    width="420px"
    onrequestclose={() => (c.confirmAttachment = false)}
  >
    <div class="attach-confirm">
      <h2 id="{uid}-attach-title">{t("compose.attachmentCheck.title")}</h2>
      <p id="{uid}-attach-message">{t("compose.attachmentCheck.message")}</p>
      <div class="actions">
        <button class="btn" type="button" onclick={() => c.sendWithoutAttachment()}>
          {t("compose.attachmentCheck.sendAnyway")}
        </button>
        <!-- svelte-ignore a11y_autofocus -- focus the safe choice ("Add attachment") so a stray Enter does not send without the file -->
        <button class="btn primary" type="button" onclick={() => c.attachFromPrompt()} autofocus>
          {t("compose.attachmentCheck.addAttachment")}
        </button>
      </div>
    </div>
  </Modal>
{/if}

<style>
  .attach-confirm {
    display: flex;
    flex-direction: column;
    padding: var(--space-5) var(--space-6) var(--space-4);
  }
  h2 {
    margin: 0 0 var(--space-2);
    font-size: var(--text-lg);
    font-weight: 600;
  }
  p {
    margin: 0 0 var(--space-5);
    color: var(--text-secondary);
    line-height: 1.5;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
