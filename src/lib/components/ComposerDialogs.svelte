<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import type { ComposeController } from "#lib/compose-controller.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";

  // The confirmations of either composer: discard, a save that failed on close, and a send that may duplicate.
  let { c }: { c: ComposeController } = $props();
</script>

{#if c.confirm === "discard"}
  <ConfirmDialog
    title={c.hasDraft ? tr("Discard this draft?", "¿Descartar este borrador?") : tr("Discard this message?", "¿Descartar este mensaje?")}
    message={c.hasDraft
      ? tr("The draft saved on the server will be deleted.", "Se eliminará el borrador guardado en el servidor.")
      : tr("Your changes will be lost. Nothing was saved to the server.", "Se perderán tus cambios. No se guardó nada en el servidor.")}
    confirmLabel={tr("Discard", "Descartar")}
    danger
    onconfirm={() => void c.discard()}
    oncancel={() => (c.confirm = null)}
  />
{:else if c.confirm === "unsaved"}
  <ConfirmDialog
    title={tr("Draft could not be saved", "No se pudo guardar el borrador")}
    message={tr(`${c.draftError} Keep editing, or discard your latest changes.`, `${c.draftError} Sigue editando o descarta tus últimos cambios.`)}
    confirmLabel={tr("Discard changes", "Descartar cambios")}
    danger
    onconfirm={() => c.discardUnsaved()}
    oncancel={() => (c.confirm = null)}
  />
{/if}

{#if c.confirmRetry}
  <ConfirmDialog
    title={tr("Send again?", "¿Enviar de nuevo?")}
    message={tr("The previous delivery may have succeeded. Check Sent first to avoid sending a duplicate.", "Es posible que el envío anterior se haya completado. Revisa Enviados para evitar enviar un duplicado.")}
    confirmLabel={tr("Send again", "Enviar de nuevo")}
    danger
    onconfirm={() => c.retrySend()}
    oncancel={() => (c.confirmRetry = false)}
  />
{/if}
