<script lang="ts">
  import { t } from "#lib/i18n";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { onMount } from "svelte";
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { IdentitySelection, type IdentitySelectionState } from "#lib/identity-selection";
  import { mail } from "#lib/store.svelte";
  import type { Identity } from "#lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import SectionHeader from "./settings/SectionHeader.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Modal from "./Modal.svelte";
  import Card from "./settings/Card.svelte";

  const uid = $props.id();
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
      label: t("common.actionsFor", { name: identity.email }),
      items: [
        { label: t("common.edit"), icon: "compose", run: () => edit(identity) },
        { label: t("common.delete"), icon: "trash", danger: true, run: () => (confirmDelete = identity) },
      ],
    };
  }
  onMount(() => { if (mail.accounts.items[0]) switchAccount(mail.accounts.items[0].id); });
</script>

<section class="identities" aria-label={t("identities.title")}>
  <SectionHeader title={t("identities.title")}>
    {#snippet actions()}
      {#if mail.accounts.items.length}
        <button type="button" class="btn" disabled={busy || view.loading} onclick={openNew}><Icon name="plus" size={14} /> {t("identities.new")}</button>
      {/if}
    {/snippet}
  </SectionHeader>
  {#if mail.accounts.items.length}
    <Card>
      <div class="account">
        <label for="identity-account">{t("folder.form.account")}</label>
        <ThemedSelect id="identity-account" variant="field" label={t("identities.accountLabel")} value={view.accountId} options={mail.accounts.items.map((a) => ({ value: a.id, label: a.email }))} disabled={busy} onchange={switchAccount} />
      </div>
      {#if view.loading}<p class="note">{t("identities.loading")}</p>{/if}
      {#if view.error}<div class="alert" role="alert">{t("compose.identitiesError")} {view.error}</div>{/if}
      {#if !view.loading && !view.error && !view.identities.length}
        <p class="note">{t("identities.empty")}</p>
      {/if}
      {#each view.identities as identity (identity.id)}
        <div class="item">
          <div class="text">
            <span class="title">{identity.displayName || identity.email}</span>
            <span class="sub">{identity.email}{identity.replyTo ? ` · ${t("reader.replyTo")}: ${identity.replyTo}` : ""}</span>
          </div>
          <button type="button" class="icon-btn" aria-haspopup="menu" aria-label={t("common.actionsFor", { name: identity.email })} disabled={busy} onclick={(e) => openMenu(e, identity)}><Icon name="more" size={16} /></button>
        </div>
      {/each}
    </Card>
    {#if error && editing === null}<div class="alert" role="alert">{error}</div>{/if}
  {:else}<p class="note">{t("identities.noAccounts")}</p>{/if}
</section>

{#if menu}
  <Menu x={menu.x} y={menu.y} items={menu.items} label={menu.label} onclose={() => (menu = null)} />
{/if}

{#if editing !== null}
  <Modal labelledby="{uid}-title" width="460px" onrequestclose={() => !busy && closeSheet()}>
    <form class="sheet" onsubmit={(e) => { e.preventDefault(); void save(); }}>
      <h3 id="{uid}-title">{editing ? t("identities.editTitle") : t("identities.new")}</h3>
      <div class="sheet-body" use:scrollEdge>
        <label class="field"><span class="field-label">{t("common.displayName")}</span><input class="input" bind:value={displayName} disabled={busy} /></label>
        <label class="field"><span class="field-label">{t("identities.senderAddress")}</span><input class="input" type="email" bind:value={email} disabled={busy} /><span class="hint">{t("identities.senderAddressHint")}</span></label>
        <label class="field"><span class="field-label">{t("identities.replyToOptional")}</span><input class="input" type="email" bind:value={replyTo} disabled={busy} /></label>
        {#if error}<div class="alert" role="alert">{error}</div>{/if}
      </div>
      <div class="actions">
        <button class="btn" type="button" disabled={busy} onclick={closeSheet}>{t("common.cancel")}</button>
        <button class="btn primary" type="submit" disabled={busy || view.loading || !email.trim()}>{t("common.save")}</button>
      </div>
    </form>
  </Modal>
{/if}

{#if confirmDelete}
  <ConfirmDialog
    title={t("identities.deleteTitle", { email: confirmDelete.email })}
    message={t("identities.deleteMessage")}
    confirmLabel={t("identities.deleteConfirm")}
    danger
    {busy}
    onconfirm={remove}
    oncancel={() => !busy && (confirmDelete = null)}
  />
{/if}

<style>
  .identities { margin-top: var(--space-6); }
  .account, .item { display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); padding: 10px 16px; }
  .account :global(.themed-select) { width: 260px; max-width: 60%; }
  .note { margin: 0; padding: var(--space-3) var(--space-4); color: var(--text-secondary); }
  .text { display: flex; flex-direction: column; min-width: 0; }
  .title { font-weight: 500; overflow-wrap: anywhere; }
  .sub { font-size: var(--text-sm); color: var(--text-secondary); overflow-wrap: anywhere; }
  .sheet { display: flex; flex-direction: column; flex: 1; min-height: 0; gap: var(--space-3); padding: var(--space-4); }
  .sheet h3 { flex: none; margin: 0; font-size: var(--text-lg); }
  .sheet-body { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: var(--space-3); --scroll-fade-bg: var(--surface-overlay); }
  .field { display: flex; flex-direction: column; gap: 4px; }
  .hint { font-size: var(--text-sm); color: var(--text-secondary); }
  .actions { flex: none; display: flex; justify-content: flex-end; gap: var(--space-2); }
</style>
