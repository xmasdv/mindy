<script lang="ts">
  import { api } from "#lib/api";
  import { errorDetail, userMessage } from "#lib/errors";
  import { editErrors, formFromAccount, isOAuth, needsConnectionTest, passwordRequired, providerLine, showsSignInAgain, toUpdate, type AccountEditForm } from "#lib/accounts-settings";
  import { accountColor } from "#lib/avatar";
  import { t } from "#lib/i18n";
  import { dropIds, reorderedIds } from "#lib/rules";
  import ReorderList from "./ReorderList.svelte";
  import SectionHeader from "./settings/SectionHeader.svelte";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import { ui } from "#lib/ui.svelte";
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
  let menu = $state<{ account: Account; index: number; x: number; y: number } | null>(null);
  let deleting = $state<Account | null>(null);
  let editing = $state<Account | null>(null);
  let form = $state<AccountEditForm | null>(null);
  let attempted = $state(false);
  let editError = $state<string | null>(null);
  /** Accounts whose sign-in was rejected; read when the list opens and after each sign-in. */
  let paused = $state<string[]>([]);
  /** The account whose browser sign-in runs now, if any. */
  let signingIn = $state<string | null>(null);

  $effect(() => {
    void api.authPausedAccounts().then((ids) => (paused = ids)).catch(() => (paused = []));
  });

  async function signInAgain(account: Account) {
    if (signingIn) return;
    signingIn = account.id;
    error = null;
    try {
      await api.reauthAccount(account.id);
      paused = paused.filter((id) => id !== account.id);
      toasts.success(t("accounts.signedInAgain"));
      void mail.refresh();
    } catch (e) {
      // Cancelling is the user's own choice, so it is not reported as a failure.
      if (errorDetail(e) !== "cancelled") error = userMessage(e);
    } finally {
      signingIn = null;
    }
  }

  function cancelSignIn() {
    void api.cancelSignIn().catch(() => {});
  }

  const oauth = $derived(editing ? isOAuth(editing) : false);
  const errors = $derived(form && editing ? editErrors(form, oauth, editing) : {});
  const needsPassword = $derived(!!editing && !!form && passwordRequired(editing, form));
  const testing = $derived(!!editing && !!form && needsConnectionTest(editing, form));

  function openMenu(e: MouseEvent, account: Account, index: number) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { account, index, x: r.right - 180, y: r.bottom + 4 };
  }

  function menuItems(account: Account, index: number): MenuItem[] {
    const last = mail.accounts.items.length - 1;
    return [
      { label: t("common.edit"), icon: "compose", run: () => startEdit(account) },
      { label: t("common.moveUp"), disabled: index === 0, run: () => void reorder(reorderedIds(mail.accounts.items, index, -1)) },
      { label: t("common.moveDown"), disabled: index === last, run: () => void reorder(reorderedIds(mail.accounts.items, index, 1)) },
      { label: t("common.delete"), icon: "trash", danger: true, run: () => (deleting = account) },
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
      toasts.success(t("accounts.saved"));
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
    <form class="editor" novalidate onsubmit={save} aria-label={t("accounts.editTitle")}>
      <h4>{t("accounts.editTitle")} · {editing.email}</h4>
      <div class="field">
        <label for="acc-edit-name">{t("common.displayName")}</label>
        <input id="acc-edit-name" class="input" bind:value={form.displayName} disabled={busy} maxlength="100" aria-invalid={attempted && !!errors.displayName} />
        {#if attempted && errors.displayName}<span class="field-error">{errors.displayName}</span>{/if}
        <span class="hint">{t("accounts.displayNameHint")}</span>
      </div>

      {#if oauth}
        <p class="hint">{t("accounts.googleOnlyName")}</p>
      {:else}
        <div class="field">
          <label for="acc-edit-user">{t("accounts.usernameLabel")}</label>
          <input id="acc-edit-user" class="input" bind:value={form.username} disabled={busy} spellcheck="false" aria-invalid={attempted && !!errors.username} />
          {#if attempted && errors.username}<span class="field-error">{errors.username}</span>{/if}
        </div>

        <fieldset>
          <legend>IMAP</legend>
          <div class="grid">
            <div class="field">
              <label for="acc-imap-host">{t("accounts.server")}</label>
              <input id="acc-imap-host" class="input" bind:value={form.imapHost} disabled={busy} spellcheck="false" aria-invalid={attempted && !!errors.imapHost} />
              {#if attempted && errors.imapHost}<span class="field-error">{errors.imapHost}</span>{/if}
            </div>
            <div class="field">
              <label for="acc-imap-port">{t("common.port")}</label>
              <input id="acc-imap-port" class="input" type="number" min="1" max="65535" bind:value={form.imapPort} disabled={busy} aria-invalid={attempted && !!errors.imapPort} />
              {#if attempted && errors.imapPort}<span class="field-error">{errors.imapPort}</span>{/if}
            </div>
            <div class="field">
              <label for="acc-imap-sec">{t("common.security")}</label>
              <ThemedSelect id="acc-imap-sec" variant="field" label={t("accounts.imapSecurity")} value={form.imapSecurity} options={SECURITY_OPTIONS} disabled={busy} onchange={(v) => form && (form.imapSecurity = v as Security)} />
            </div>
          </div>
        </fieldset>

        <fieldset>
          <legend>SMTP</legend>
          <div class="grid">
            <div class="field">
              <label for="acc-smtp-host">{t("accounts.server")}</label>
              <input id="acc-smtp-host" class="input" bind:value={form.smtpHost} disabled={busy} spellcheck="false" aria-invalid={attempted && !!errors.smtpHost} />
              {#if attempted && errors.smtpHost}<span class="field-error">{errors.smtpHost}</span>{/if}
            </div>
            <div class="field">
              <label for="acc-smtp-port">{t("common.port")}</label>
              <input id="acc-smtp-port" class="input" type="number" min="1" max="65535" bind:value={form.smtpPort} disabled={busy} aria-invalid={attempted && !!errors.smtpPort} />
              {#if attempted && errors.smtpPort}<span class="field-error">{errors.smtpPort}</span>{/if}
            </div>
            <div class="field">
              <label for="acc-smtp-sec">{t("common.security")}</label>
              <ThemedSelect id="acc-smtp-sec" variant="field" label={t("accounts.smtpSecurity")} value={form.smtpSecurity} options={SECURITY_OPTIONS} disabled={busy} onchange={(v) => form && (form.smtpSecurity = v as Security)} />
            </div>
          </div>
        </fieldset>

        <div class="field">
          <label for="acc-edit-pass">{t("common.password")}{#if needsPassword} *{/if}</label>
          <input id="acc-edit-pass" class="input" type="password" bind:value={form.password} disabled={busy} required={needsPassword} aria-required={needsPassword} aria-invalid={attempted && !!errors.password} autocomplete="new-password" placeholder={needsPassword ? t("accounts.passwordRequiredPlaceholder") : t("accounts.passwordKeepPlaceholder")} />
          {#if attempted && errors.password}<span class="field-error">{errors.password}</span>{/if}
          <span class="hint">{needsPassword ? t("accounts.passwordRequiredHint") : t("accounts.passwordKeychainHint")}</span>
        </div>
      {/if}

      {#if testing}
        <p class="hint">{t("accounts.testBeforeSaveHint")}</p>
      {/if}
      {#if editError}<div class="alert" role="alert"><Icon name="alert" /> <span>{editError}</span></div>{/if}
      <div class="actions">
        <button class="btn primary" type="submit" disabled={busy}>
          {#if busy && testing}<span class="spinner"></span> {t("accounts.testingConnection")}{:else}{t("common.save")}{/if}
        </button>
        <button class="btn" type="button" disabled={busy} onclick={stopEdit}>{t("common.cancel")}</button>
      </div>
    </form>
  {:else}
    {#if error}<div class="alert" role="alert">{error}</div>{/if}
    <SectionHeader title={t("accounts.yourAccounts")}>
      {#snippet actions()}
        <button class="btn quiet" type="button" onclick={() => { ui.settingsOpen = false; mail.ui.openAddAccount({ returnToSettings: true }); }}><Icon name="plus" size={14} /> {t("common.addAccount")}</button>
      {/snippet}
    </SectionHeader>
    {#if mail.accounts.items.length}
      {#if mail.accounts.items.length > 1}
        <p class="hint">{t("accounts.reorderHint")}</p>
      {/if}
      <Card>
       <ReorderList items={mail.accounts.items} key={(a) => a.id} enabled={!busy} onmove={(from, to) => void reorder(dropIds(mail.accounts.items, from, to))}>
        {#snippet row(account, index)}
          <div class="item">
            <span class="swatch" style:background={accountColor(account.id)} aria-hidden="true"></span>
            <span class="text">
              <span class="name">{account.displayName}</span>
              <span class="sub">{account.email}</span>
              <span class="sub">{providerLine(account)}</span>
            </span>
            {#if showsSignInAgain(account, paused)}
              {#if signingIn === account.id}
                <span class="spinner" aria-hidden="true"></span>
                <button class="btn quiet" type="button" onclick={cancelSignIn}>{t("common.cancel")}</button>
              {:else}
                <button class="btn" type="button" disabled={!!signingIn || busy} onclick={() => void signInAgain(account)}>{t("accounts.signInAgain")}</button>
              {/if}
            {/if}
            <button class="btn quiet icon" type="button" aria-label={t("common.optionsFor", { name: account.email })} aria-haspopup="menu" disabled={busy} onclick={(e) => openMenu(e, account, index)}><Icon name="more" size={16} /></button>
          </div>
        {/snippet}
       </ReorderList>
      </Card>
    {:else}
      <p class="hint">{t("accounts.empty")}</p>
    {/if}
  {/if}
</div>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={t("sidebar.accountOptions")} items={menuItems(menu.account, menu.index)} onclose={() => (menu = null)} />
{/if}

{#if deleting}
  <ConfirmDialog
    title={t("accounts.deleteTitle")}
    message={t("accounts.deleteMessage", { email: deleting.email })}
    confirmLabel={t("common.delete")}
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
  .editor h4 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .item {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 14px 18px;
  }
  .swatch {
    flex: none;
    width: 6px;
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
    font-size: 13.5px;
    font-weight: 600;
    line-height: 1.35;
  }
  .name,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .icon {
    flex: none;
    min-height: 30px;
    width: 30px;
    padding: 0;
  }
  .editor {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: 18px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-card);
    background: var(--surface-raised);
    box-shadow: var(--card-shadow);
  }
  fieldset {
    margin: 0;
    padding: var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }
  legend {
    padding: 0 var(--space-1);
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-secondary);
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
    padding-top: var(--space-1);
  }
</style>
