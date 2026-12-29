<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { t, tp } from "#lib/i18n";
  import { mail } from "#lib/store.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
  import Switch from "./settings/Switch.svelte";
  import { toasts } from "#lib/toast.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { resetSenderLogos } from "#lib/sender-logo.svelte";
  import { filterSenders } from "#lib/trusted-senders";
  import { contacts } from "#lib/stores/contacts.svelte";

  let enabled = $state<boolean | null>(null);
  let busy = $state(false);
  let confirming = $state(false);
  let removing = $state<string | null>(null);
  let logosEnabled = $state<boolean | null>(null);
  let logosBusy = $state(false);
  let markerEnabled = $state<boolean | null>(null);
  let markerBusy = $state(false);

  async function toggleMarker(next: boolean) {
    if (markerEnabled === null || markerBusy) return;
    markerBusy = true;
    try {
      await api.setListAuthenticityMarker(next);
      markerEnabled = next;
      mail.prefs.listAuthenticityMarker = next;
    } catch (e) {
      toasts.error(t("settings.changeFailed", { reason: userMessage(e) }));
    } finally {
      markerBusy = false;
    }
  }

  async function toggleLogos(next: boolean) {
    if (logosEnabled === null || logosBusy) return;
    logosBusy = true;
    try {
      await api.setBrandLogosEnabled(next);
      logosEnabled = next;
      resetSenderLogos();
    } catch (e) {
      toasts.error(t("settings.changeFailed", { reason: userMessage(e) }));
    } finally {
      logosBusy = false;
    }
  }

  async function clearLogos() {
    logosBusy = true;
    try {
      await api.clearBrandLogos();
      resetSenderLogos();
      toasts.success(t("privacy.logosDeleted"));
    } catch (e) {
      toasts.error(t("privacy.logosDeleteFailed", { reason: userMessage(e) }));
    } finally {
      logosBusy = false;
    }
  }
  let query = $state("");
  let confirmingAll = $state(false);
  let confirmingContacts = $state(false);
  let contactsBusy = $state(false);

  onMount(() => {
    contacts.loadSettings().catch((e) => toasts.error(t("contacts.settingsFailed", { reason: userMessage(e) })));
  });

  async function setCounting(count: boolean) {
    contactsBusy = true;
    try {
      await contacts.setSettings({ ...contacts.settings, countRecipients: count });
    } catch (e) {
      toasts.error(t("contacts.settingsFailed", { reason: userMessage(e) }));
    } finally {
      contactsBusy = false;
    }
  }

  /** Deletes every contact and the book's key. Also the explicit "reset" when the book cannot be read. */
  async function eraseContacts() {
    contactsBusy = true;
    try {
      await contacts.erase();
      toasts.success(t("contacts.reset.done"));
      confirmingContacts = false;
    } catch (e) {
      toasts.error(t("contacts.reset.failed", { reason: userMessage(e) }));
    } finally {
      contactsBusy = false;
    }
  }

  const visible = $derived(filterSenders(mail.reader.trustedSenders, query));

  async function removeSender(email: string) {
    removing = email;
    await mail.untrustSenders([email]);
    removing = null;
    if (mail.reader.trustedSenders.includes(email)) return;
    toasts.countdown(
      (s) => t("privacy.removedCountdown", { email, seconds: s }),
      6,
      {
        label: t("common.undo"),
        run: async () => {
          try {
            await api.trustSender(email);
          } catch (e) {
            toasts.error(t("privacy.restoreFailed", { reason: userMessage(e) }));
          }
          await mail.loadTrustedSenders();
        },
      },
    );
  }

  async function removeAll() {
    const all = [...mail.reader.trustedSenders];
    if (!all.length) return;
    busy = true;
    try {
      // One call for all of them (it reports its own failure); the store method also drops the cached message details.
      await mail.untrustSenders(all);
    } finally {
      busy = false;
      confirmingAll = false;
      query = "";
    }
  }

  onMount(async () => {
    void mail.loadTrustedSenders();
    const [cacheResult, logosResult, markerResult] = await Promise.allSettled([
      api.getHeaderCacheEnabled(),
      api.getBrandLogosEnabled(),
      api.getListAuthenticityMarker(),
    ]);
    enabled = cacheResult.status === "fulfilled" ? cacheResult.value : null;
    logosEnabled = logosResult.status === "fulfilled" ? logosResult.value : null;
    if (markerResult.status === "fulfilled") {
      markerEnabled = markerResult.value;
      mail.prefs.listAuthenticityMarker = markerEnabled;
    } else {
      markerEnabled = null;
    }
  });

  async function toggle(next: boolean) {
    if (enabled === null || busy) return;
    busy = true;
    try {
      await api.setHeaderCacheEnabled(next);
      enabled = next;
      if (!next) toasts.success(t("privacy.indexDisabledErased"));
    } catch (e) {
      toasts.error(t("settings.changeFailed", { reason: userMessage(e) }));
    } finally {
      busy = false;
    }
  }

  async function erase() {
    busy = true;
    try {
      await api.clearHeaderCache();
      toasts.success(t("privacy.indexErased"));
      confirming = false;
    } catch (e) {
      toasts.error(t("privacy.indexEraseFailed", { reason: userMessage(e) }));
    } finally {
      busy = false;
    }
  }
</script>

<Card title={t("privacy.trustedTitle")}>
  <Row label={t("privacy.remoteImages")} hint={t("privacy.remoteImagesHint")}>
    <span class="count">{tp("privacy.trustedCount", mail.reader.trustedSenders.length)}</span>
  </Row>
  {#if mail.reader.trustedSenders.length}
    <div class="tools">
      <input
        class="input search"
        type="search"
        bind:value={query}
        placeholder={t("privacy.searchPlaceholder")}
        aria-label={t("privacy.searchLabel")}
        autocomplete="off"
        spellcheck="false"
      />
      <button class="btn small quiet" type="button" disabled={busy} onclick={() => (confirmingAll = true)}>{t("privacy.removeAll")}</button>
    </div>
    {#if visible.length}
      <ul class="senders" aria-label={t("privacy.trustedTitle")}>
        {#each visible as email (email)}
          <li>
            <span class="email" title={email}>{email}</span>
            <button class="x" type="button" disabled={removing === email || busy} aria-label={t("common.removeItem", { name: email })} title={t("common.remove")} onclick={() => removeSender(email)}>×</button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="empty">{t("privacy.noResults")}</p>
    {/if}
  {:else}
    <p class="empty">{t("privacy.noTrusted")}</p>
  {/if}
</Card>

<Card title={t("privacy.logosTitle")}>
  <Row interactive label={t("privacy.logosLabel")} hint={t("privacy.logosHint")}>
    <Switch checked={logosEnabled ?? true} disabled={logosEnabled === null || logosBusy} onchange={toggleLogos} />
  </Row>
  <Row label={t("privacy.deleteLogos")} hint={t("privacy.deleteLogosHint")}>
    <button class="btn small" type="button" disabled={logosBusy} onclick={clearLogos}>{t("privacy.deleteLogos")}</button>
  </Row>
</Card>

<Card title={t("privacy.authenticityTitle")}>
  <Row interactive label={t("privacy.listMarkerLabel")} hint={t("privacy.listMarkerHint")}>
    <Switch
      checked={markerEnabled ?? true}
      disabled={markerEnabled === null || markerBusy}
      label={t("privacy.listMarkerLabel")}
      onchange={toggleMarker}
    />
  </Row>
</Card>

<Card title={t("privacy.localDataTitle")}>
  <Row interactive label={t("privacy.indexLabel")} hint={t("privacy.indexHint")}>
    <Switch checked={enabled ?? true} disabled={enabled === null || busy} onchange={toggle} />
  </Row>
  <Row label={t("privacy.eraseIndex")} hint={t("privacy.eraseIndexHint")}>
    <button class="btn small danger" type="button" disabled={busy || enabled === null} onclick={() => (confirming = true)}>{t("privacy.eraseIndex")}</button>
  </Row>
</Card>

<Card title={t("contacts.privacy.title")}>
  {#if contacts.failure}
    <Row label={t("contacts.unreadable.title")} hint={contacts.failure.detail === "unreadable" ? t("contacts.unreadable.body") : contacts.failure.message}>
      {#if contacts.failure.detail === "unreadable"}
        <button class="btn small danger" type="button" disabled={contactsBusy} onclick={() => (confirmingContacts = true)}>{t("contacts.reset.action")}</button>
      {/if}
    </Row>
  {/if}
  <Row interactive label={t("contacts.privacy.countLabel")} hint={t("contacts.privacy.countHint")}>
    <Switch checked={contacts.settings.countRecipients} disabled={contactsBusy} label={t("contacts.privacy.countLabel")} onchange={setCounting} />
  </Row>
  <Row label={t("contacts.privacy.eraseLabel")} hint={t("contacts.privacy.eraseHint")}>
    <button class="btn small danger" type="button" disabled={contactsBusy} onclick={() => (confirmingContacts = true)}>{t("contacts.privacy.eraseAction")}</button>
  </Row>
</Card>

{#if confirmingContacts}
  <ConfirmDialog
    title={t("contacts.privacy.eraseTitle")}
    message={t("contacts.privacy.eraseMessage")}
    confirmLabel={t("contacts.privacy.eraseConfirm")}
    danger
    busy={contactsBusy}
    onconfirm={eraseContacts}
    oncancel={() => (confirmingContacts = false)}
  />
{/if}

{#if confirmingAll}
  <ConfirmDialog
    title={t("privacy.removeAllTitle")}
    message={t("privacy.removeAllMessage", { count: mail.reader.trustedSenders.length })}
    confirmLabel={t("privacy.removeAll")}
    danger
    {busy}
    onconfirm={removeAll}
    oncancel={() => (confirmingAll = false)}
  />
{/if}

{#if confirming}
  <ConfirmDialog
    title={t("privacy.eraseIndexTitle")}
    message={t("privacy.eraseIndexMessage")}
    confirmLabel={t("privacy.eraseConfirm")}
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
    background: var(--selection-rest);
    color: var(--text-primary);
  }
  .x:focus-visible {
    outline: 2px solid var(--border-focus);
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
