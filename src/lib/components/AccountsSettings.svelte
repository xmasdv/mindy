<script lang="ts">
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { editErrors, formFromAccount, isOAuth, needsConnectionTest, passwordRequired, providerLine, toUpdate, type AccountEditForm } from "#lib/accounts-settings";
  import { accountColor } from "#lib/avatar";
  import { tr } from "#lib/locale.svelte";
  import { dropIds, reorderedIds } from "#lib/rules";
  import { reorderItem } from "#lib/reorder";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import type { Account, Security } from "#lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Card from "./settings/Card.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";

  const SECURITY_OPTIONS = [
    { value: "tls", label: "TLS" },
    { value: "starttls", label: "STARTTLS" },
  ];

  let busy = $state(false);
  let error = $state<string | null>(null);
  let dragFrom = $state<number | null>(null);
  let dragOver = $state<number | null>(null);
  let listEl = $state<HTMLDivElement>();
  let menu = $state<{ account: Account; index: number; x: number; y: number } | null>(null);
  let deleting = $state<Account | null>(null);
  let editing = $state<Account | null>(null);
  let form = $state<AccountEditForm | null>(null);
  let attempted = $state(false);
  let editError = $state<string | null>(null);

  const oauth = $derived(editing ? isOAuth(editing) : false);
  const errors = $derived(form && editing ? editErrors(form, oauth, editing) : {});
  const needsPassword = $derived(!!editing && !!form && passwordRequired(editing, form));
  const testing = $derived(!!editing && !!form && needsConnectionTest(editing, form));

  function openMenu(e: MouseEvent, account: Account, index: number) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { account, index, x: r.right - 180, y: r.bottom + 4 };
  }

  function menuItems(account: Account, index: number): MenuItem[] {
    const last = mail.accounts.length - 1;
    return [
      { label: tr("Edit", "Editar"), icon: "compose", run: () => startEdit(account) },
      { label: tr("Move up", "Subir"), disabled: index === 0, run: () => void reorder(reorderedIds(mail.accounts, index, -1)) },
      { label: tr("Move down", "Bajar"), disabled: index === last, run: () => void reorder(reorderedIds(mail.accounts, index, 1)) },
      { label: tr("Delete", "Eliminar"), icon: "trash", danger: true, run: () => (deleting = account) },
    ];
  }

  async function reorder(ids: string[] | null) {
    if (!ids || busy) return;
    busy = true;
    error = null;
    try {
      await mail.reorderAccounts(ids);
    } catch (e) {
      error = userMessage(e);
    } finally {
      busy = false;
    }
  }

  async function confirmDelete() {
    const account = deleting;
    if (!account || busy) return;
    busy = true;
    try {
      await mail.removeAccount(account.id);
    } finally {
      busy = false;
      deleting = null;
    }
  }

  function startEdit(account: Account) {
    editing = account;
    form = formFromAccount(account);
    attempted = false;
    editError = null;
  }

  function stopEdit() {
    editing = null;
    form = null;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!form || !editing || busy) return;
    attempted = true;
    editError = null;
    if (Object.keys(errors).length) return;
    busy = true;
    try {
      const saved = await api.updateAccount(toUpdate(form));
      mail.accountUpdated(saved);
      toasts.success(tr("Account saved", "Cuenta guardada"));
      stopEdit();
    } catch (e) {
      // Nothing was changed: the stored settings and password are untouched.
      editError = userMessage(e);
    } finally {
      if (form) form.password = "";
      busy = false;
    }
  }
</script>

<div class="accounts">
  {#if editing && form}
    <form class="editor" novalidate onsubmit={save} aria-label={tr("Edit account", "Editar cuenta")}>
      <h4>{tr("Edit account", "Editar cuenta")} · {editing.email}</h4>
      <div class="field">
        <label for="acc-edit-name">{tr("Display name", "Nombre visible")}</label>
        <input id="acc-edit-name" class="input" bind:value={form.displayName} disabled={busy} maxlength="100" aria-invalid={attempted && !!errors.displayName} />
        {#if attempted && errors.displayName}<span class="field-error">{errors.displayName}</span>{/if}
        <span class="hint">{tr("Also used as the sender name of this account's messages.", "También es el nombre del remitente de los mensajes de esta cuenta.")}</span>
      </div>

      {#if oauth}
        <p class="hint">{tr("This account signs in with Google, so only its name can be edited.", "Esta cuenta inicia sesión con Google, por lo que solo se puede editar su nombre.")}</p>
      {:else}
        <div class="field">
          <label for="acc-edit-user">{tr("Username (IMAP and SMTP)", "Usuario (IMAP y SMTP)")}</label>
          <input id="acc-edit-user" class="input" bind:value={form.username} disabled={busy} spellcheck="false" aria-invalid={attempted && !!errors.username} />
          {#if attempted && errors.username}<span class="field-error">{errors.username}</span>{/if}
        </div>

        <fieldset>
          <legend>IMAP</legend>
          <div class="grid">
            <div class="field">
              <label for="acc-imap-host">{tr("Server", "Servidor")}</label>
              <input id="acc-imap-host" class="input" bind:value={form.imapHost} disabled={busy} spellcheck="false" aria-invalid={attempted && !!errors.imapHost} />
              {#if attempted && errors.imapHost}<span class="field-error">{errors.imapHost}</span>{/if}
            </div>
            <div class="field">
              <label for="acc-imap-port">{tr("Port", "Puerto")}</label>
              <input id="acc-imap-port" class="input" type="number" min="1" max="65535" bind:value={form.imapPort} disabled={busy} aria-invalid={attempted && !!errors.imapPort} />
              {#if attempted && errors.imapPort}<span class="field-error">{errors.imapPort}</span>{/if}
            </div>
            <div class="field">
              <label for="acc-imap-sec">{tr("Security", "Seguridad")}</label>
              <ThemedSelect id="acc-imap-sec" variant="field" label={tr("IMAP security", "Seguridad IMAP")} value={form.imapSecurity} options={SECURITY_OPTIONS} disabled={busy} onchange={(v) => form && (form.imapSecurity = v as Security)} />
            </div>
          </div>
        </fieldset>

        <fieldset>
          <legend>SMTP</legend>
          <div class="grid">
            <div class="field">
              <label for="acc-smtp-host">{tr("Server", "Servidor")}</label>
              <input id="acc-smtp-host" class="input" bind:value={form.smtpHost} disabled={busy} spellcheck="false" aria-invalid={attempted && !!errors.smtpHost} />
              {#if attempted && errors.smtpHost}<span class="field-error">{errors.smtpHost}</span>{/if}
            </div>
            <div class="field">
              <label for="acc-smtp-port">{tr("Port", "Puerto")}</label>
              <input id="acc-smtp-port" class="input" type="number" min="1" max="65535" bind:value={form.smtpPort} disabled={busy} aria-invalid={attempted && !!errors.smtpPort} />
              {#if attempted && errors.smtpPort}<span class="field-error">{errors.smtpPort}</span>{/if}
            </div>
            <div class="field">
              <label for="acc-smtp-sec">{tr("Security", "Seguridad")}</label>
              <ThemedSelect id="acc-smtp-sec" variant="field" label={tr("SMTP security", "Seguridad SMTP")} value={form.smtpSecurity} options={SECURITY_OPTIONS} disabled={busy} onchange={(v) => form && (form.smtpSecurity = v as Security)} />
            </div>
          </div>
        </fieldset>

        <div class="field">
          <label for="acc-edit-pass">{tr("Password", "Contraseña")}{#if needsPassword} *{/if}</label>
          <input id="acc-edit-pass" class="input" type="password" bind:value={form.password} disabled={busy} required={needsPassword} aria-required={needsPassword} aria-invalid={attempted && !!errors.password} autocomplete="new-password" placeholder={needsPassword ? tr("Required to use a different server", "Obligatoria para usar otro servidor") : tr("Leave blank to keep the current one", "Déjala en blanco para conservar la actual")} />
          {#if attempted && errors.password}<span class="field-error">{errors.password}</span>{/if}
          <span class="hint">{needsPassword ? tr("The saved password is not sent to a different server; type it again.", "La contraseña guardada no se envía a otro servidor; escríbela de nuevo.") : tr("Stored in your system keychain; the saved password is never shown.", "Se guarda en el llavero del sistema; la contraseña guardada nunca se muestra.")}</span>
        </div>
      {/if}

      {#if testing}
        <p class="hint">{tr("Mindy will test the connection before saving. If it fails, nothing changes.", "Mindy probará la conexión antes de guardar. Si falla, no se cambia nada.")}</p>
      {/if}
      {#if editError}<div class="alert" role="alert"><Icon name="alert" /> <span>{editError}</span></div>{/if}
      <div class="actions">
        <button class="btn primary" type="submit" disabled={busy}>
          {#if busy && testing}<span class="spinner"></span> {tr("Testing connection…", "Probando conexión…")}{:else}{tr("Save", "Guardar")}{/if}
        </button>
        <button class="btn" type="button" disabled={busy} onclick={stopEdit}>{tr("Cancel", "Cancelar")}</button>
      </div>
    </form>
  {:else}
    {#if error}<div class="alert" role="alert">{error}</div>{/if}
    <div class="head">
      <h4>{tr("Your accounts", "Tus cuentas")}</h4>
      <button class="btn quiet" type="button" onclick={() => (mail.addAccountOpen = true)}>+ {tr("Add account", "Agregar cuenta")}</button>
    </div>
    {#if mail.accounts.length}
      {#if mail.accounts.length > 1}
        <p class="hint">{tr("This order is used by the sidebar, the combined views and the account pickers. Drag an account or use its ⋯ menu to change it.", "Este orden lo usan la barra lateral, las vistas combinadas y los selectores de cuenta. Arrastra una cuenta o usa su menú ⋯ para cambiarlo.")}</p>
      {/if}
      <Card>
       <div class="reorder" bind:this={listEl}>
        {#each mail.accounts as account, index (account.id)}
          <div
            data-reorder-item
            class={["item", mail.accounts.length > 1 && "draggable", dragFrom === index && "dragging", dragOver === index && dragFrom !== index && "over"]}
            {@attach reorderItem(index, () => listEl, {
              enabled: () => !busy && mail.accounts.length > 1,
              onover: (to) => { dragOver = to; dragFrom = to === null ? null : index; },
              onmove: (from, to) => void reorder(dropIds(mail.accounts, from, to)),
            })}
          >
            <span class="swatch" style:background={accountColor(account.id)} aria-hidden="true"></span>
            <span class="text">
              <span class="name">{account.displayName}</span>
              <span class="sub">{account.email}</span>
              <span class="sub">{providerLine(account)}</span>
            </span>
            <button class="btn quiet icon" type="button" aria-label={tr(`Options for ${account.email}`, `Opciones de ${account.email}`)} aria-haspopup="menu" disabled={busy} onclick={(e) => openMenu(e, account, index)}><Icon name="more" size={16} /></button>
          </div>
        {/each}
       </div>
      </Card>
    {:else}
      <p class="hint">{tr("No accounts yet.", "Aún no hay cuentas.")}</p>
    {/if}
  {/if}
</div>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={tr("Account options", "Opciones de la cuenta")} items={menuItems(menu.account, menu.index)} onclose={() => (menu = null)} />
{/if}

{#if deleting}
  <ConfirmDialog
    title={tr("Delete account?", "¿Eliminar la cuenta?")}
    message={tr(`${deleting.email} will be removed from Mindy, with its saved password, rules and local index. Your mail stays on the server.`, `${deleting.email} se quitará de Mindy, junto con su contraseña guardada, sus reglas y su índice local. Tu correo permanece en el servidor.`)}
    confirmLabel={tr("Delete", "Eliminar")}
    danger
    {busy}
    onconfirm={confirmDelete}
    oncancel={() => (deleting = null)}
  />
{/if}

<style>
  .accounts {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .hint {
    margin: 0;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }
  .head h4,
  .editor h4 {
    margin: 0;
    font-size: var(--text-md);
    overflow-wrap: anywhere;
  }
  .item {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
  }
  .reorder > :global(* + *) {
    border-top: 1px solid var(--border-subtle);
  }
  .item.draggable {
    cursor: grab;
    touch-action: none;
  }
  .item.dragging {
    opacity: 0.5;
  }
  .item.over {
    background: var(--selection-hover);
  }
  .swatch {
    flex: none;
    width: 14px;
    height: 36px;
    border-radius: var(--radius-pill);
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .name {
    font-weight: 600;
  }
  .name,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    color: var(--text-secondary);
  }
  .icon {
    flex: none;
  }
  .editor {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  fieldset {
    margin: 0;
    padding: var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }
  legend {
    padding: 0 var(--space-1);
    font-weight: 600;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 90px 130px;
    gap: var(--space-3);
  }
  @media (max-width: 640px) {
    .grid {
      grid-template-columns: 1fr 1fr;
    }
  }
  .actions {
    display: flex;
    gap: var(--space-2);
  }
</style>
