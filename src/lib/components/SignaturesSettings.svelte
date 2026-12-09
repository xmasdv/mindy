<script lang="ts">
  import { tr } from "$lib/locale.svelte";
  import { errorMessage } from "$lib/api";
  import { mail } from "$lib/store.svelte";
  import { toasts } from "$lib/toast.svelte";
  import type { Signature } from "$lib/types";
  import { onMount } from "svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import RichTextEditor from "./RichTextEditor.svelte";

  // Signature HTML is limited by the backend (512 KB); keep inline logos small.
  const MAX_IMAGE_BYTES = 300_000;

  /** Id of the signature being edited; "" while creating a new one; null when none is open. */
  let selectedId = $state<string | null>(null);
  let name = $state("");
  let html = $state("");
  let initialHtml = $state("");
  // Re-creates the editor when another signature is opened.
  let editorKey = $state(0);
  let saving = $state(false);
  let error = $state<string | null>(null);
  let confirmDelete = $state<Signature | null>(null);
  let deleting = $state(false);
  let defaultError = $state<string | null>(null);

  onMount(() => {
    void mail.ensureSignatures().then(() => {
      const first = mail.signatures[0];
      if (first && selectedId === null) open(first);
    });
  });

  function open(signature: Signature) {
    selectedId = signature.id;
    name = signature.name;
    html = signature.html;
    initialHtml = signature.html;
    error = null;
    editorKey++;
  }

  function startNew() {
    selectedId = "";
    name = "";
    html = "";
    initialHtml = "<p></p>";
    error = null;
    editorKey++;
  }

  async function save() {
    if (selectedId === null || saving) return;
    saving = true;
    error = null;
    try {
      const saved = await mail.saveSignature({ id: selectedId, name, html });
      selectedId = saved.id;
      name = saved.name;
      html = saved.html;
      toasts.success(tr(`Saved signature “${saved.name}”`, `Se guardó la firma “${saved.name}”`));
    } catch (e) {
      error = errorMessage(e);
    } finally {
      saving = false;
    }
  }

  async function remove() {
    const target = confirmDelete;
    if (!target) return;
    deleting = true;
    try {
      await mail.deleteSignature(target.id);
      confirmDelete = null;
      if (selectedId === target.id) {
        selectedId = null;
        const next = mail.signatures[0];
        if (next) open(next);
      }
    } catch (e) {
      toasts.error(tr(`Could not delete signature: ${errorMessage(e)}`, `No se pudo eliminar la firma: ${errorMessage(e)}`));
    } finally {
      deleting = false;
    }
  }

  async function setDefault(accountId: string, signatureId: string) {
    defaultError = null;
    try {
      await mail.setDefaultSignature(accountId, signatureId || null);
    } catch (e) {
      defaultError = errorMessage(e);
    }
  }
</script>

<section class="signatures" aria-labelledby="signatures-title">
  <h3 id="signatures-title">{tr("Signatures", "Firmas")}</h3>
  <p class="lead">{tr("Saved on this computer as settings, never as mail. A default signature is added to new messages and replies.", "Se guardan en esta computadora como configuración, no como correo. La firma predeterminada se agrega a los mensajes nuevos y respuestas.")}</p>

  <div class="layout">
    <div class="list">
      <ul aria-label={tr("Saved signatures", "Firmas guardadas")}>
        {#each mail.signatures as s (s.id)}
          <li>
            <button type="button" class="item" class:selected={selectedId === s.id} aria-current={selectedId === s.id} onclick={() => open(s)}>
              {s.name}
            </button>
          </li>
        {/each}
      </ul>
      <button type="button" class="btn" onclick={startNew}><Icon name="plus" size={14} /> {tr("New signature", "Nueva firma")}</button>
    </div>

    <div class="edit">
      {#if selectedId === null}
        <p class="empty">{mail.signatures.length ? tr("Choose a signature to edit it.", "Elige una firma para editarla.") : tr("No signatures yet. Create one to get started.", "Aún no hay firmas. Crea una para comenzar.")}</p>
      {:else}
        <label class="field">
          <span class="field-label">{tr("Name", "Nombre")}</span>
          <input class="input" bind:value={name} placeholder={tr("Work, Personal…", "Trabajo, personal…")} maxlength="80" disabled={saving} />
        </label>
        <div class="editor-box">
          {#key editorKey}
            <RichTextEditor content={initialHtml} label={tr("Signature", "Firma")} remoteImages maxImageBytes={MAX_IMAGE_BYTES} disabled={saving} onchange={(value) => (html = value)} />
          {/key}
        </div>
        {#if error}
          <div class="alert" role="alert"><Icon name="alert" /> <span>{error}</span></div>
        {/if}
        <div class="actions">
          <button type="button" class="btn primary" onclick={save} disabled={saving || !name.trim()}>
            {#if saving}<span class="spinner"></span>{/if} {tr("Save", "Guardar")}
          </button>
          {#if selectedId}
            {@const current = mail.signatures.find((s) => s.id === selectedId)}
            {#if current}
              <button type="button" class="btn danger" onclick={() => (confirmDelete = current)} disabled={saving}><Icon name="trash" size={14} /> {tr("Delete", "Eliminar")}</button>
            {/if}
          {/if}
        </div>
      {/if}
    </div>
  </div>

  <h4>{tr("Default signature per account", "Firma predeterminada por cuenta")}</h4>
  {#each mail.accounts as account (account.id)}
    <label class="default-row">
      <span class="who">{account.email}</span>
      <select class="select" value={mail.signatureDefaults[account.id] ?? ""} onchange={(e) => setDefault(account.id, e.currentTarget.value)} aria-label={tr(`Default signature for ${account.email}`, `Firma predeterminada para ${account.email}`)}>
        <option value="">{tr("No signature", "Sin firma")}</option>
        {#each mail.signatures as s (s.id)}
          <option value={s.id}>{s.name}</option>
        {/each}
      </select>
    </label>
  {/each}
  {#if defaultError}
    <div class="alert" role="alert"><Icon name="alert" /> <span>{defaultError}</span></div>
  {/if}
</section>

{#if confirmDelete}
  <ConfirmDialog
    title={tr(`Delete “${confirmDelete.name}”?`, `¿Eliminar “${confirmDelete.name}”?`)}
    message={tr("The signature is removed and no longer used as a default. Messages already sent keep it.", "La firma se elimina y deja de ser la predeterminada. Los mensajes enviados la conservan.")}
    confirmLabel={tr("Delete signature", "Eliminar firma")}
    danger
    busy={deleting}
    onconfirm={remove}
    oncancel={() => !deleting && (confirmDelete = null)}
  />
{/if}

<style>
  .signatures {
    padding: var(--space-4) var(--space-5) var(--space-5);
  }
  h3 {
    margin: 0 0 var(--space-1);
    font-size: var(--text-lg);
    font-weight: 600;
  }
  h4 {
    margin: var(--space-5) 0 var(--space-2);
    font-size: var(--text-md);
    font-weight: 600;
  }
  .lead {
    margin: 0 0 var(--space-4);
    color: var(--text-secondary);
  }
  .layout {
    display: grid;
    grid-template-columns: 200px minmax(0, 1fr);
    gap: var(--space-4);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    align-items: stretch;
  }
  .list ul {
    margin: 0;
    padding: 0;
    list-style: none;
    max-height: 300px;
    overflow-y: auto;
  }
  .item {
    width: 100%;
    padding: 6px 10px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-primary);
    text-align: start;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .item:hover {
    background: var(--action-quiet-hover);
  }
  .item.selected {
    background: var(--selection-rest);
    font-weight: 600;
  }
  .edit {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-width: 0;
  }
  .empty {
    margin: 0;
    color: var(--text-secondary);
  }
  .editor-box {
    display: flex;
    flex-direction: column;
    height: 260px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .actions {
    display: flex;
    gap: var(--space-2);
  }
  .default-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: 4px 0;
  }
  .who {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .default-row .select {
    width: 220px;
  }
</style>
