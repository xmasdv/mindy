<script lang="ts">
  import { t } from "#lib/i18n";
  import type { ComposeController } from "#lib/compose-controller.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";

  // The confirmations of either composer: discard, a save that failed on close, and a send that may duplicate.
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
