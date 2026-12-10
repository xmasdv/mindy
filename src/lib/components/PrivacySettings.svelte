<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorMessage } from "#lib/api";
  import { tr } from "#lib/locale.svelte";
  import { toasts } from "#lib/toast.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";

  let enabled = $state<boolean | null>(null);
  let busy = $state(false);
  let confirming = $state(false);

  onMount(async () => {
    try {
      enabled = await api.getHeaderCacheEnabled();
    } catch {
      enabled = null;
    }
  });

  async function toggle(next: boolean) {
    if (enabled === null || busy) return;
    busy = true;
    try {
      await api.setHeaderCacheEnabled(next);
      enabled = next;
      if (!next) toasts.success(tr("Local header index turned off and erased", "Índice local de cabeceras desactivado y borrado"));
    } catch (e) {
      toasts.error(tr(`Could not change this setting: ${errorMessage(e)}`, `No se pudo cambiar esta opción: ${errorMessage(e)}`));
    } finally {
      busy = false;
    }
  }

  async function erase() {
    busy = true;
    try {
      await api.clearHeaderCache();
      toasts.success(tr("Local header index erased", "Índice local borrado"));
      confirming = false;
    } catch (e) {
      toasts.error(tr(`Could not erase the index: ${errorMessage(e)}`, `No se pudo borrar el índice: ${errorMessage(e)}`));
    } finally {
      busy = false;
    }
  }
</script>

<div class="cache">
  <label class="row">
    <span class="text">
      <span class="name">{tr("Keep an encrypted local index of headers", "Guardar índice local cifrado de cabeceras")}</span>
      <span class="hint">{tr("Stores only the sender, subject, date, read/starred/answered flags and a short preview of each message, encrypted on this computer, so lists open instantly and then sync with the server. Recipients, sizes, message bodies and attachments are never stored.", "Guarda solo el remitente, el asunto, la fecha, los indicadores de leído/destacado/respondido y una vista previa breve de cada mensaje, cifrados en este equipo, para que las listas abran al instante y luego se sincronicen con el servidor. Los destinatarios, los tamaños, los cuerpos de los mensajes y los adjuntos nunca se guardan.")}</span>
    </span>
    <input
      class="switch"
      type="checkbox"
      role="switch"
      disabled={enabled === null || busy}
      checked={enabled ?? true}
      onchange={(event) => toggle(event.currentTarget.checked)}
    />
  </label>
  <div class="erase">
    <button class="btn small" type="button" disabled={busy || enabled === null} onclick={() => (confirming = true)}>{tr("Erase local index", "Borrar índice local")}</button>
  </div>
</div>

{#if confirming}
  <ConfirmDialog
    title={tr("Erase local index?", "¿Borrar índice local?")}
    message={tr("The stored headers are deleted from this computer. Your mail stays on the server, and lists are read from it again.", "Se eliminan las cabeceras guardadas en este equipo. Tu correo permanece en el servidor y las listas se vuelven a leer desde él.")}
    confirmLabel={tr("Erase", "Borrar")}
    danger
    {busy}
    onconfirm={erase}
    oncancel={() => (confirming = false)}
  />
{/if}

<style>
  .cache {
    margin-top: var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-3);
    cursor: pointer;
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .name {
    font-weight: 600;
  }
  .hint {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .erase {
    padding: 0 var(--space-3) var(--space-3);
  }
  .btn.small {
    min-height: 26px;
    padding: 2px 10px;
    font-size: var(--text-sm);
  }
  .switch {
    appearance: none;
    position: relative;
    flex: none;
    width: 34px;
    height: 20px;
    margin: 0;
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: var(--surface-base);
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease), border-color var(--dur-fast) var(--ease);
  }
  .switch::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--border-strong);
    transition: transform var(--dur-fast) var(--ease), background-color var(--dur-fast) var(--ease);
  }
  .switch:checked {
    border-color: var(--selection-edge);
    background: var(--selection-edge);
  }
  .switch:checked::after {
    transform: translateX(14px);
    background: var(--surface-base);
  }
  .switch:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
  }
  .switch:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
