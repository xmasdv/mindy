<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "#lib/i18n";
  import { mail } from "#lib/store.svelte";
  import { emptyDraft, formatAddress } from "#lib/format";
  import { initialsOf, primaryAddress } from "#lib/contacts/rank";
  import { avatarHue } from "#lib/reader-avatar";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { toasts } from "#lib/toast.svelte";
  import type { Contact } from "#lib/ipc-types.generated";
  import type { Address } from "#lib/types";
  import Modal from "./Modal.svelte";
  import Icon from "./Icon.svelte";

  // The card of one person. `contact` is null for a sender who is not in the book yet: then `address`
  // is shown with "Add to contacts", which asks the parent to open the editor prefilled from it.
  interface Props {
    contact: Contact | null;
    address?: Address | null;
    onclose: () => void;
    onedit?: () => void;
    onadd?: (address: Address) => void;
  }
  const uid = $props.id();
  let { contact, address = null, onclose, onedit, onadd }: Props = $props();

  const primary = $derived(contact ? primaryAddress(contact) : address);
  const name = $derived(contact?.displayName || address?.name || address?.email || "");
  let photo = $state<string | null>(null);

  onMount(() => {
    let live = true;
    if (contact?.hasPhoto) void contacts.photoFor(contact.id).then((found) => { if (live) photo = found; });
    return () => { live = false; };
  });

  /** A new message with the person's address in To, in the account that is open. */
  function write() {
    const account = mail.activeAccount ?? mail.currentAccount ?? mail.accounts.items[0];
    if (!account || !primary) {
      toasts.error(t("contacts.card.noAccount"));
      return;
    }
    mail.composer.openInline({ ...emptyDraft(account.id), to: formatAddress(primary) });
    onclose();
  }

  function searchFrom() {
    if (!primary) return;
    mail.search(primary.email);
    onclose();
  }
</script>

<Modal labelledby="{uid}-title" width="440px" onrequestclose={onclose}>
  <div class="card">
    <header>
      <span class="avatar" style:background="hsl({avatarHue(primary ?? undefined)} 45% 42%)" aria-hidden="true">
        {#if photo}<img src={photo} alt="" />{:else}{initialsOf(name, primary?.email ?? "")}{/if}
      </span>
      <div class="who">
        <h2 id="{uid}-title">{name || t("contacts.card.unnamed")}</h2>
        {#if contact?.title || contact?.org}<p class="org">{[contact?.title, contact?.org].filter(Boolean).join(" · ")}</p>{/if}
      </div>
    </header>

    <div class="body">
      {#if contact}
        <dl>
          {#each contact.emails as email, i (i)}
            <dt>{i === 0 ? t("contacts.card.email") : ""}</dt><dd>{email.value}</dd>
          {/each}
          {#each contact.phones as phone, i (i)}
            <dt>{i === 0 ? t("contacts.card.phone") : ""}</dt><dd>{phone.value}</dd>
          {/each}
          {#if contact.notes}<dt>{t("contacts.card.notes")}</dt><dd class="notes">{contact.notes}</dd>{/if}
        </dl>
      {:else if address}
        <p class="hint">{t("contacts.card.notInBook")}</p>
        <dl><dt>{t("contacts.card.email")}</dt><dd>{address.email}</dd></dl>
      {/if}
    </div>

    <footer>
      <div class="actions">
        <button class="btn primary" type="button" disabled={!primary} onclick={write}><Icon name="compose" size={16} /> {t("contacts.card.write")}</button>
        <button class="btn" type="button" disabled={!primary} onclick={searchFrom}><Icon name="search" size={16} /> {t("contacts.card.searchMail")}</button>
      </div>
      {#if contact && !contact.readOnly && onedit}
        <button class="btn quiet" type="button" onclick={onedit}>{t("contacts.card.edit")}</button>
      {:else if !contact && address && onadd}
        <button class="btn quiet" type="button" onclick={() => onadd(address)}>{t("contacts.card.add")}</button>
      {/if}
    </footer>
  </div>
</Modal>

<style>
  .card { display: flex; flex-direction: column; max-height: min(560px, calc(100vh - 120px)); }
  header { display: flex; align-items: center; gap: var(--space-3); padding: var(--space-4) var(--space-5) var(--space-3); }
  .avatar { flex: none; display: grid; place-items: center; overflow: hidden; width: 56px; height: 56px; border-radius: 50%; color: var(--avatar-text); font-size: var(--text-lg); font-weight: 600; }
  .avatar img { width: 100%; height: 100%; object-fit: cover; }
  .who { min-width: 0; }
  h2 { margin: 0; font-size: var(--text-lg); font-weight: 600; overflow-wrap: anywhere; }
  .org, .hint { margin: 2px 0 0; color: var(--text-secondary); font-size: var(--text-sm); }
  .body { flex: 1; min-height: 0; overflow-y: auto; padding: 0 var(--space-5) var(--space-3); }
  dl { display: grid; grid-template-columns: 90px 1fr; gap: 6px var(--space-3); margin: var(--space-2) 0 0; font-size: var(--text-sm); }
  dt { color: var(--text-secondary); }
  dd { margin: 0; min-width: 0; overflow-wrap: anywhere; }
  .notes { white-space: pre-wrap; }
  footer { display: flex; align-items: center; justify-content: space-between; gap: var(--space-3); padding: var(--space-3) var(--space-5) var(--space-4); border-top: 1px solid var(--border-subtle); flex-wrap: wrap; }
  .actions { display: flex; gap: var(--space-2); flex-wrap: wrap; }
  .actions .btn { display: inline-flex; align-items: center; gap: 6px; }
</style>
