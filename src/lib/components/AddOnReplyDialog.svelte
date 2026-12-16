<script lang="ts">
  import { contactFor } from "#lib/contacts/add-on-reply";
  import { addOffer } from "#lib/contacts/add-offer.svelte";
  import { userMessage } from "#lib/errors";
  import { t, tp } from "#lib/i18n";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { toasts } from "#lib/toast.svelte";
  import Modal from "./Modal.svelte";

  // The list for a reply that went to several people not in the book: all checked, the user unticks any.
  let unticked = $state<string[]>([]);
  let busy = $state(false);

  const list = $derived(addOffer.list);
  const chosen = $derived((list ?? []).filter((address) => !unticked.includes(address.email)));

  // A new list starts with everyone ticked.
  $effect(() => {
    if (addOffer.list) unticked = [];
  });

  function toggle(email: string) {
    unticked = unticked.includes(email) ? unticked.filter((e) => e !== email) : [...unticked, email];
  }

  async function add() {
    busy = true;
    const now = new Date();
    let added = 0;
    try {
      // Saved one by one: a failure stops here and the ones already saved stay saved.
      for (const address of chosen) {
        await contacts.save(contactFor(address, now), null);
        added += 1;
      }
      addOffer.close();
      toasts.success(tp("contacts.addOnReply.added", added, { count: added }));
    } catch (e) {
      if (added > 0) toasts.success(tp("contacts.addOnReply.added", added, { count: added }));
      toasts.error(userMessage(e));
    } finally {
      busy = false;
    }
  }
</script>

{#if list}
  <Modal labelledby="add-offer-title" width="440px" onrequestclose={() => addOffer.close()}>
    <h2 id="add-offer-title" class="title">{tp("contacts.addOnReply.many", list.length, { count: list.length })}</h2>
    <p class="hint">{t("contacts.addOnReply.pickHint")}</p>
    <ul class="people">
      {#each list as address (address.email)}
        <li>
          <label class="person">
            <input type="checkbox" checked={!unticked.includes(address.email)} onchange={() => toggle(address.email)} />
            <span class="name">{address.name ?? address.email}</span>
            {#if address.name}<span class="mail">{address.email}</span>{/if}
          </label>
        </li>
      {/each}
    </ul>
    <div class="actions">
      <button class="btn" type="button" onclick={() => addOffer.close()}>{t("common.cancel")}</button>
      <button class="btn primary" type="button" disabled={busy || chosen.length === 0} onclick={() => void add()}>{t("contacts.addOnReply.action")}</button>
    </div>
  </Modal>
{/if}

<style>
  .title {
    margin: 0 0 var(--space-2);
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .hint {
    margin: 0 0 var(--space-3);
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .people {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin: 0;
    padding: 0;
    max-height: 320px;
    overflow-y: auto;
    list-style: none;
  }
  .person {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    padding: var(--space-1) 0;
    cursor: pointer;
  }
  .name {
    font-weight: 500;
  }
  .mail {
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-4);
  }
</style>
