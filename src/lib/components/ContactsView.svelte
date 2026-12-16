<script lang="ts">
  import { tick } from "svelte";
  import { t, tp } from "#lib/i18n";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { initialsOf, primaryAddress, searchContacts } from "#lib/contacts/rank";
  import { avatarHue } from "#lib/reader-avatar";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { userMessage } from "#lib/errors";
  import { toasts } from "#lib/toast.svelte";
  import Icon from "./Icon.svelte";
  import ContactCard from "./ContactCard.svelte";
  import ContactEditor from "./ContactEditor.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";

  // The address book: one search field that filters as you type, a plain list, and one New button.
  // Keys: typing searches (the field keeps focus), Arrow keys move, Enter opens, Escape clears.
  const uid = $props.id();
  let query = $state("");
  let cursor = $state(0);
  let searchEl = $state<HTMLInputElement>();
  let rootEl = $state<HTMLElement>();
  let openId = $state<string | null>(null);
  let editing = $state<string | "new" | null>(null);
  let resetting = $state(false);
  let resetBusy = $state(false);

  const shown = $derived(searchContacts(contacts.book.contacts, query));
  const index = $derived(Math.min(cursor, Math.max(shown.length - 1, 0)));
  const openContact = $derived(contacts.book.contacts.find((c) => c.id === openId) ?? null);
  const failure = $derived(contacts.failure);
  const unreadable = $derived(failure?.detail === "unreadable");

  $effect(() => {
    void contacts.ensureLoaded();
    void tick().then(() => searchEl?.focus());
  });

  $effect(() => {
    // Keep the keyboard row in view while arrows move through a long list.
    if (shown.length) document.getElementById(`${uid}-row-${index}`)?.scrollIntoView({ block: "nearest" });
  });

  function onsearchkeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!shown.length) return;
      cursor = event.key === "ArrowDown" ? Math.min(index + 1, shown.length - 1) : Math.max(index - 1, 0);
    } else if (event.key === "Enter") {
      const row = shown[index];
      if (!row) return;
      event.preventDefault();
      openId = row.id;
    } else if (event.key === "Escape" && query) {
      // Clears the search; with nothing typed, Escape belongs to the dialog around the view.
      event.preventDefault();
      event.stopPropagation();
      query = "";
      cursor = 0;
    }
  }

  /** Typing with focus on the page or on a row starts a search, as the owner asked: no click needed first. */
  function typeToSearch(event: KeyboardEvent) {
    if (openId || editing !== null || resetting || !searchEl || !rootEl) return;
    if (event.key.length !== 1 || event.ctrlKey || event.metaKey || event.altKey) return;
    const target = event.target as HTMLElement | null;
    if (!target || !(target === document.body || rootEl.contains(target))) return;
    if (target.closest("input, textarea, select, button, [contenteditable]")) return;
    event.preventDefault();
    query += event.key;
    cursor = 0;
    searchEl.focus();
  }

  async function resetBook() {
    resetBusy = true;
    try {
      await contacts.erase();
      toasts.success(t("contacts.reset.done"));
      resetting = false;
    } catch (e) {
      toasts.error(t("contacts.reset.failed", { reason: userMessage(e) }));
    } finally {
      resetBusy = false;
    }
  }
</script>

<svelte:window onkeydown={typeToSearch} />

<div class="contacts" bind:this={rootEl}>
  {#if failure}
    <div class="notice" role="alert">
      <Icon name="alert" size={22} />
      <p class="title">{t("contacts.unreadable.title")}</p>
      <p class="detail">{unreadable ? t("contacts.unreadable.body") : failure.message}</p>
      {#if unreadable}
        <button class="btn danger" type="button" onclick={() => (resetting = true)}>{t("contacts.reset.action")}</button>
      {/if}
    </div>
  {:else}
    <div class="bar">
      <label class="search">
        <Icon name="search" size={16} />
        <input
          bind:this={searchEl}
          bind:value={query}
          type="search"
          role="combobox"
          aria-label={t("contacts.search")}
          placeholder={t("contacts.searchPlaceholder")}
          aria-autocomplete="list"
          aria-expanded={shown.length > 0}
          aria-controls="{uid}-list"
          aria-activedescendant={shown.length ? `${uid}-row-${index}` : undefined}
          autocomplete="off"
          spellcheck="false"
          oninput={() => (cursor = 0)}
          onkeydown={onsearchkeydown}
        />
      </label>
      <button class="btn primary" type="button" onclick={() => (editing = "new")}><Icon name="plus" size={16} /> {t("contacts.new")}</button>
    </div>

    {#if !contacts.loaded}
      <p class="empty">{t("contacts.loading")}</p>
    {:else if contacts.book.contacts.length === 0}
      <div class="empty">
        <p class="title">{t("contacts.empty.title")}</p>
        <p>{t("contacts.empty.body")}</p>
      </div>
    {:else if shown.length === 0}
      <div class="empty">
        <p class="title">{t("contacts.noMatch.title", { query })}</p>
        <p>{t("contacts.noMatch.body")}</p>
        <button class="btn" type="button" onclick={() => { query = ""; cursor = 0; }}>{t("contacts.noMatch.clear")}</button>
      </div>
    {:else}
      <p class="count" aria-live="polite">{query ? tp("contacts.count.matching", shown.length) : tp("contacts.count.all", shown.length)}</p>
      <ul id="{uid}-list" class="list" role="listbox" aria-label={t("contacts.listLabel")} use:scrollEdge>
        {#each shown as row, i (row.id)}
          {@const address = primaryAddress(row)}
          <!-- svelte-ignore a11y_click_events_have_key_events -- rows are picked with the mouse; the search field owns the keyboard (Enter opens the highlighted row) -->
          <li id="{uid}-row-{i}" role="option" aria-selected={i === index} class={["row", i === index && "cursor"]} onclick={() => (openId = row.id)}>
            <span class="avatar" style:background="hsl({avatarHue(address ?? undefined)} 45% 42%)" aria-hidden="true">{initialsOf(row.displayName, address?.email ?? "")}</span>
            <span class="who">
              <span class="name">{row.displayName}</span>
              {#if address}<span class="mail">{address.email}</span>{/if}
            </span>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</div>

{#if openContact}
  <ContactCard contact={openContact} onclose={() => (openId = null)} onedit={() => { editing = openContact.id; openId = null; }} />
{/if}

{#if editing !== null}
  <ContactEditor contactId={editing === "new" ? null : editing} onclose={() => (editing = null)} />
{/if}

{#if resetting}
  <ConfirmDialog
    title={t("contacts.reset.title")}
    message={t("contacts.reset.message")}
    confirmLabel={t("contacts.reset.action")}
    danger
    busy={resetBusy}
    onconfirm={resetBook}
    oncancel={() => (resetting = false)}
  />
{/if}

<style>
  .contacts { display: flex; flex-direction: column; gap: var(--space-3); min-height: 0; }
  .bar { display: flex; gap: var(--space-2); align-items: center; }
  .search { flex: 1; display: flex; align-items: center; gap: 8px; min-width: 0; padding: 0 10px; border: 1px solid var(--border-default); border-radius: var(--radius-md); background: var(--surface-base); color: var(--text-secondary); }
  .search:focus-within { border-color: var(--border-focus); }
  .search input { flex: 1; min-width: 0; height: 36px; border: 0; outline: 0; background: transparent; color: var(--text-primary); font: inherit; font-size: var(--text-md, inherit); }
  .bar .btn { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
  .count { margin: 0; font-size: var(--text-sm); color: var(--text-secondary); }
  .list { list-style: none; margin: 0; padding: 0; max-height: 380px; overflow-y: auto; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); }
  .row { display: flex; align-items: center; gap: var(--space-3); padding: 8px 12px; cursor: pointer; min-width: 0; }
  .row + .row { border-top: 1px solid var(--border-subtle); }
  .row:hover { background: var(--selection-rest); }
  .row.cursor { box-shadow: inset 3px 0 0 var(--selection-edge); background: var(--selection-rest); }
  .avatar { flex: none; display: grid; place-items: center; width: 34px; height: 34px; border-radius: 50%; color: var(--avatar-text); font-size: var(--text-sm); font-weight: 600; }
  .who { display: flex; flex-direction: column; min-width: 0; }
  .name { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mail { font-size: var(--text-sm); color: var(--text-secondary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .empty, .notice { display: flex; flex-direction: column; align-items: flex-start; gap: var(--space-2); padding: var(--space-5) var(--space-4); border: 1px dashed var(--border-default); border-radius: var(--radius-md); color: var(--text-secondary); }
  .empty p, .notice p { margin: 0; }
  .title { color: var(--text-primary); font-weight: 600; }
  .notice .detail { overflow-wrap: anywhere; }
</style>
