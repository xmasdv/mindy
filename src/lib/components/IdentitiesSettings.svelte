<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { onMount } from "svelte";
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { IdentitySelection, type IdentitySelectionState } from "#lib/identity-selection";
  import { mail } from "#lib/store.svelte";
  import type { Identity } from "#lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Modal from "./Modal.svelte";
  import Card from "./settings/Card.svelte";

  let view = $state<IdentitySelectionState>({ accountId: "", selectedId: "", identities: [], error: null, loading: false });
  const selection = new IdentitySelection(api.listIdentities, (state) => { view = state; });
  /** The sheet: null when closed, "" for a new identity, else the id being edited. */
  let editing = $state<string | null>(null);
  let displayName = $state("");
  let email = $state("");
  let replyTo = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let menu = $state<{ x: number; y: number; items: MenuItem[]; label: string } | null>(null);
  let confirmDelete = $state<Identity | null>(null);

  function closeSheet() { editing = null; displayName = ""; email = ""; replyTo = ""; error = null; }
  function switchAccount(id: string) { closeSheet(); void selection.switchAccount(id); }
  function openNew() { closeSheet(); editing = ""; }
  function edit(identity: Identity) {
    editing = identity.id; displayName = identity.displayName; email = identity.email; replyTo = identity.replyTo ?? ""; error = null;
  }
  async function save() {
    if (!view.accountId || busy || editing === null) return;
    busy = true; error = null;
    try {
      await api.saveIdentity(view.accountId, { id: editing, displayName, email, replyTo: replyTo.trim() || null });
      closeSheet();
      await selection.switchAccount(view.accountId);
    } catch (e) { error = userMessage(e); }
    finally { busy = false; }
  }
  async function remove() {
    const target = confirmDelete;
    if (!target || !view.accountId || busy) return;
    busy = true; error = null;
    try {
      await api.deleteIdentity(view.accountId, target.id);
      confirmDelete = null;
      await selection.switchAccount(view.accountId);
    } catch (e) { error = userMessage(e); confirmDelete = null; }
    finally { busy = false; }
  }
  function openMenu(event: MouseEvent, identity: Identity) {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: rect.right - 180,
      y: rect.bottom + 4,
      label: tr(`Actions for ${identity.email}`, `Acciones para ${identity.email}`),
      items: [
        { label: tr("Edit", "Editar"), icon: "compose", run: () => edit(identity) },
        { label: tr("Delete", "Eliminar"), icon: "trash", danger: true, run: () => (confirmDelete = identity) },
      ],
    };
  }
  onMount(() => { if (mail.accounts[0]) switchAccount(mail.accounts[0].id); });
</script>

<section class="identities" aria-label={tr("Sender identities", "Identidades de remitente")}>
  <div class="head">
    <h4>{tr("Sender identities", "Identidades de remitente")}</h4>
    {#if mail.accounts.length}
      <button type="button" class="btn quiet" disabled={busy || view.loading} onclick={openNew}><Icon name="plus" size={14} /> {tr("New identity", "Nueva identidad")}</button>
    {/if}
  </div>
  {#if mail.accounts.length}
    <Card>
      <div class="account">
        <label for="identity-account">{tr("Account", "Cuenta")}</label>
        <ThemedSelect id="identity-account" variant="field" label={tr("Identity account", "Cuenta de la identidad")} value={view.accountId} options={mail.accounts.map((a) => ({ value: a.id, label: a.email }))} disabled={busy} onchange={switchAccount} />
      </div>
      {#if view.loading}<p class="note">{tr("Loading identities…", "Cargando identidades…")}</p>{/if}
      {#if view.error}<div class="alert" role="alert">{tr("Could not load identities:", "No se pudieron cargar las identidades:")} {view.error}</div>{/if}
      {#if !view.loading && !view.error && !view.identities.length}
        <p class="note">{tr("No extra identities. Add an alias your provider allows you to send from.", "Sin identidades adicionales. Agrega un alias desde el que tu proveedor te permita enviar.")}</p>
      {/if}
      {#each view.identities as identity (identity.id)}
        <div class="item">
          <div class="text">
            <span class="title">{identity.displayName || identity.email}</span>
            <span class="sub">{identity.email}{identity.replyTo ? ` · ${tr("Reply-To", "Responder a")}: ${identity.replyTo}` : ""}</span>
          </div>
          <button type="button" class="icon-btn" aria-haspopup="menu" aria-label={tr(`Actions for ${identity.email}`, `Acciones para ${identity.email}`)} disabled={busy} onclick={(e) => openMenu(e, identity)}><Icon name="more" size={16} /></button>
        </div>
      {/each}
    </Card>
    {#if error && editing === null}<div class="alert" role="alert">{error}</div>{/if}
  {:else}<p class="note">{tr("Add an account to configure identities.", "Agrega una cuenta para configurar identidades.")}</p>{/if}
</section>

{#if menu}
  <Menu x={menu.x} y={menu.y} items={menu.items} label={menu.label} onclose={() => (menu = null)} />
{/if}

{#if editing !== null}
  <Modal label={editing ? tr("Edit identity", "Editar identidad") : tr("New identity", "Nueva identidad")} width="460px" onrequestclose={() => !busy && closeSheet()}>
    <form class="sheet" onsubmit={(e) => { e.preventDefault(); void save(); }}>
      <h3>{editing ? tr("Edit identity", "Editar identidad") : tr("New identity", "Nueva identidad")}</h3>
      <label class="field"><span class="field-label">{tr("Display name", "Nombre visible")}</span><input class="input" bind:value={displayName} disabled={busy} /></label>
      <label class="field"><span class="field-label">{tr("Sender address", "Dirección del remitente")}</span><input class="input" type="email" bind:value={email} disabled={busy} /><span class="hint">{tr("Your provider must allow this address.", "Tu proveedor debe permitir esta dirección.")}</span></label>
      <label class="field"><span class="field-label">{tr("Reply-To (optional)", "Responder a (opcional)")}</span><input class="input" type="email" bind:value={replyTo} disabled={busy} /></label>
      {#if error}<div class="alert" role="alert">{error}</div>{/if}
      <div class="actions">
        <button class="btn" type="button" disabled={busy} onclick={closeSheet}>{tr("Cancel", "Cancelar")}</button>
        <button class="btn primary" type="submit" disabled={busy || view.loading || !email.trim()}>{tr("Save", "Guardar")}</button>
      </div>
    </form>
  </Modal>
{/if}

{#if confirmDelete}
  <ConfirmDialog
    title={tr(`Delete “${confirmDelete.email}”?`, `¿Eliminar “${confirmDelete.email}”?`)}
    message={tr("You will no longer be able to send from this identity.", "Ya no podrás enviar desde esta identidad.")}
    confirmLabel={tr("Delete identity", "Eliminar identidad")}
    danger
    {busy}
    onconfirm={remove}
    oncancel={() => !busy && (confirmDelete = null)}
  />
{/if}

<style>
  .head { display: flex; align-items: center; justify-content: space-between; margin: 0 0 var(--space-2); }
  h4 { margin: 0; font-size: var(--text-sm); font-weight: 600; text-transform: uppercase; letter-spacing: 0.04em; color: var(--text-secondary); }
  .account, .item { display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); padding: var(--space-2) var(--space-4); }
  .account :global(.themed-select) { width: 260px; max-width: 60%; }
  .note { margin: 0; padding: var(--space-3) var(--space-4); color: var(--text-secondary); }
  .text { display: flex; flex-direction: column; min-width: 0; }
  .title { font-weight: 600; overflow-wrap: anywhere; }
  .sub { font-size: var(--text-sm); color: var(--text-secondary); overflow-wrap: anywhere; }
  .sheet { display: flex; flex-direction: column; gap: var(--space-3); padding: var(--space-4); }
  .sheet h3 { margin: 0; font-size: var(--text-lg); }
  .field { display: flex; flex-direction: column; gap: 4px; }
  .hint { font-size: var(--text-sm); color: var(--text-secondary); }
  .actions { display: flex; justify-content: flex-end; gap: var(--space-2); }
</style>
