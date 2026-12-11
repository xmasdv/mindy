<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { tr } from "#lib/locale.svelte";
  import { mail } from "#lib/store.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Switch from "./settings/Switch.svelte";
  import { toasts } from "#lib/toast.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { resetSenderLogos } from "#lib/sender-logo.svelte";
  import { filterSenders } from "#lib/trusted-senders";

  let enabled = $state<boolean | null>(null);
  let busy = $state(false);
  let confirming = $state(false);
  let removing = $state<string | null>(null);
  let logosEnabled = $state<boolean | null>(null);
  let logosBusy = $state(false);

  async function toggleLogos(next: boolean) {
    if (logosEnabled === null || logosBusy) return;
    logosBusy = true;
    try {
      await api.setBrandLogosEnabled(next);
      logosEnabled = next;
      resetSenderLogos();
    } catch (e) {
      toasts.error(tr(`Could not change this setting: ${userMessage(e)}`, `No se pudo cambiar esta opción: ${userMessage(e)}`));
    } finally {
      logosBusy = false;
    }
  }

  async function clearLogos() {
    logosBusy = true;
    try {
      await api.clearBrandLogos();
      resetSenderLogos();
      toasts.success(tr("Saved logos deleted", "Logos guardados borrados"));
    } catch (e) {
      toasts.error(tr(`Could not delete the logos: ${userMessage(e)}`, `No se pudieron borrar los logos: ${userMessage(e)}`));
    } finally {
      logosBusy = false;
    }
  }
  let query = $state("");
  let confirmingAll = $state(false);

  const visible = $derived(filterSenders(mail.trustedSenders, query));

  async function removeSender(email: string) {
    removing = email;
    await mail.untrustSender(email);
    removing = null;
    if (mail.trustedSenders.includes(email)) return;
    toasts.countdown(
      (s) => tr(`Removed ${email} (${s}s)`, `Se quitó ${email} (${s}s)`),
      6,
      {
        label: tr("Undo", "Deshacer"),
        run: async () => {
          try {
            await api.trustSender(email);
          } catch (e) {
            toasts.error(tr(`Could not restore sender: ${userMessage(e)}`, `No se pudo restaurar el remitente: ${userMessage(e)}`));
          }
          await mail.loadTrustedSenders();
        },
      },
    );
  }

  async function removeAll() {
    const all = [...mail.trustedSenders];
    if (!all.length) return;
    busy = true;
    try {
      for (const email of all.slice(0, -1)) await api.untrustSender(email);
      // The store method also drops cached message details and reloads the list.
      await mail.untrustSender(all[all.length - 1]);
    } catch (e) {
      toasts.error(tr(`Could not remove senders: ${userMessage(e)}`, `No se pudieron quitar los remitentes: ${userMessage(e)}`));
      await mail.loadTrustedSenders();
    } finally {
      busy = false;
      confirmingAll = false;
      query = "";
    }
  }

  onMount(async () => {
    void mail.loadTrustedSenders();
    try {
      enabled = await api.getHeaderCacheEnabled();
    } catch {
      enabled = null;
    }
    try {
      logosEnabled = await api.getBrandLogosEnabled();
    } catch {
      logosEnabled = null;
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
      toasts.error(tr(`Could not change this setting: ${userMessage(e)}`, `No se pudo cambiar esta opción: ${userMessage(e)}`));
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
      toasts.error(tr(`Could not erase the index: ${userMessage(e)}`, `No se pudo borrar el índice: ${userMessage(e)}`));
    } finally {
      busy = false;
    }
  }
</script>

<Card title={tr("Trusted senders", "Remitentes de confianza")}>
  <Row label={tr("Remote images", "Imágenes remotas")} hint={tr("Remote images are blocked by default. Images from these senders are always shown.", "Las imágenes remotas se bloquean por defecto. Las imágenes de estos remitentes siempre se muestran.")}>
    <span class="count">{mail.trustedSenders.length}</span>
  </Row>
  {#if mail.trustedSenders.length}
    <div class="tools">
      <input
        class="input search"
        type="search"
        bind:value={query}
        placeholder={tr("Search by email or domain", "Buscar por correo o dominio")}
        aria-label={tr("Search trusted senders", "Buscar remitentes de confianza")}
        autocomplete="off"
        spellcheck="false"
      />
      <button class="btn small quiet" type="button" disabled={busy} onclick={() => (confirmingAll = true)}>{tr("Remove all", "Quitar todos")}</button>
    </div>
    {#if visible.length}
      <ul class="senders" aria-label={tr("Trusted senders", "Remitentes de confianza")}>
        {#each visible as email (email)}
          <li>
            <span class="email" title={email}>{email}</span>
            <button class="x" type="button" disabled={removing === email || busy} aria-label={tr(`Remove ${email}`, `Quitar ${email}`)} title={tr("Remove", "Quitar")} onclick={() => removeSender(email)}>×</button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="empty">{tr("No results", "Sin resultados")}</p>
    {/if}
  {:else}
    <p class="empty">{tr("No trusted senders yet.", "Todavía no hay remitentes de confianza.")}</p>
  {/if}
</Card>

<Card title={tr("Sender logos", "Logos de remitentes")}>
  <Row interactive label={tr("Show sender brand logos", "Mostrar logos de marca de los remitentes")} hint={tr("Mindy consults each sender's domain once (its BIMI record and website icon) and keeps the result on this computer. No cookies or account data are sent. When off, nothing is looked up and saved logos are hidden.", "Mindy consulta una vez el dominio de cada remitente (su registro BIMI y el ícono de su sitio web) y guarda el resultado en este equipo. No se envían cookies ni datos de tu cuenta. Si está desactivado, no se consulta nada y los logos guardados se ocultan.")}>
    <Switch checked={logosEnabled ?? true} disabled={logosEnabled === null || logosBusy} onchange={toggleLogos} />
  </Row>
  <Row label={tr("Delete saved logos", "Borrar logos guardados")} hint={tr("Removes the logos stored on this computer. They are looked up again when needed.", "Elimina los logos guardados en este equipo. Se vuelven a consultar cuando hacen falta.")}>
    <button class="btn small" type="button" disabled={logosBusy} onclick={clearLogos}>{tr("Delete saved logos", "Borrar logos guardados")}</button>
  </Row>
</Card>

<Card title={tr("Local data", "Datos locales")}>
  <Row interactive label={tr("Keep an encrypted local index of headers", "Guardar índice local cifrado de cabeceras")} hint={tr("Stores only the sender, subject, date, read/starred/answered flags and a short preview of each message, encrypted on this computer, so lists open instantly and then sync with the server. Recipients, sizes, message bodies and attachments are never stored.", "Guarda solo el remitente, el asunto, la fecha, los indicadores de leído/destacado/respondido y una vista previa breve de cada mensaje, cifrados en este equipo, para que las listas abran al instante y luego se sincronicen con el servidor. Los destinatarios, los tamaños, los cuerpos de los mensajes y los adjuntos nunca se guardan.")}>
    <Switch checked={enabled ?? true} disabled={enabled === null || busy} onchange={toggle} />
  </Row>
  <Row label={tr("Erase local index", "Borrar índice local")} hint={tr("Deletes the stored headers from this computer. Your mail stays on the server.", "Elimina las cabeceras guardadas en este equipo. Tu correo permanece en el servidor.")}>
    <button class="btn small" type="button" disabled={busy || enabled === null} onclick={() => (confirming = true)}>{tr("Erase local index", "Borrar índice local")}</button>
  </Row>
</Card>

{#if confirmingAll}
  <ConfirmDialog
    title={tr("Remove all trusted senders?", "¿Quitar todos los remitentes de confianza?")}
    message={tr(`Remote images will be blocked again for all ${mail.trustedSenders.length} trusted senders.`, `Las imágenes remotas volverán a bloquearse para los ${mail.trustedSenders.length} remitentes de confianza.`)}
    confirmLabel={tr("Remove all", "Quitar todos")}
    danger
    {busy}
    onconfirm={removeAll}
    oncancel={() => (confirmingAll = false)}
  />
{/if}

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
  .count {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .empty {
    margin: 0;
    padding: var(--space-3) var(--space-4);
    color: var(--text-secondary);
  }
  .tools {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3) var(--space-2) var(--space-4);
    border-top: 1px solid var(--border-subtle);
  }
  .search {
    flex: 1;
    min-width: 0;
  }
  .senders {
    margin: 0;
    padding: 0;
    list-style: none;
    max-height: 236px;
    overflow-y: auto;
    border-top: 1px solid var(--border-subtle);
  }
  .senders li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-height: 32px;
    padding: 2px var(--space-3) 2px var(--space-4);
  }
  .senders li + li {
    border-top: 1px solid var(--border-subtle);
  }
  .email {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .x {
    flex: none;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm, 4px);
    background: transparent;
    color: var(--text-secondary);
    font-size: 16px;
    line-height: 1;
    cursor: pointer;
  }
  .x:hover:not(:disabled) {
    background: var(--bg-hover, var(--border-subtle));
    color: var(--text-primary, inherit);
  }
  .x:focus-visible {
    outline: 2px solid var(--accent, currentColor);
    outline-offset: 1px;
  }
  .x:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .btn.small {
    min-height: 26px;
    padding: 2px 10px;
    font-size: var(--text-sm);
  }
  .btn.quiet {
    background: transparent;
    border-color: transparent;
    color: var(--text-secondary);
  }
</style>
