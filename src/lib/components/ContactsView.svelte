<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { t, tp } from "#lib/i18n";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { matchedAddress, primaryAddress, searchContacts } from "#lib/contacts/rank";
  import { flattenSections, listSections, highlightSegments, recentFrom, type ListSection } from "#lib/contacts/list";
  import { layoutOffsets, OVERSCAN_ITEMS, scrollTopToReveal, visibleRange, windowSections } from "#lib/virtual-list";
  import { phoneEntries } from "#lib/contacts/actions";
  import { announceContactsWindow, onContactsAction, sendContactsAction } from "#lib/contacts/window-bridge";
  import { api, openCallLink } from "#lib/api";
  import { defaultOptions, toFilters } from "#lib/search-all";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { userMessage } from "#lib/errors";
  import { toasts } from "#lib/toast.svelte";
  import type { VcardVersion } from "#lib/ipc-types.generated";
  import type { Contact } from "#lib/ipc-types.generated";
  import Avatar from "./Avatar.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import ContactDetail, { type RecentMail } from "./ContactDetail.svelte";
  import ContactEditor from "./ContactEditor.svelte";
  import ImportWizard from "./ImportWizard.svelte";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";

  // The contacts window: a search field and the list (sections, A–Z, sticky letters) on the left, the selected
  // person on the right, where Edit turns into the form in place. Typing searches (the field keeps focus),
  // ↑/↓ move through the list, Enter selects, "/" focuses the search, Escape clears it.
  // The main window's search and "Open full record" select people here through the bridge ("search", "show").
  const uid = $props.id();
  let query = $state("");
  let cursor = $state(0);
  let selectedId = $state<string | null>(null);
  let searchEl = $state<HTMLInputElement>();
  let rootEl = $state<HTMLElement>();
  let listEl = $state<HTMLUListElement>();
  let viewportHeight = $state(0);
  let scrollTop = $state(0);
  let resetting = $state(false);
  let resetBusy = $state(false);
  let moreMenu = $state<{ x: number; y: number } | null>(null);
  let confirmingExport = $state<VcardVersion | null>(null);
  let exporting = $state(false);
  /** The import wizard takes the view's place while it is open (it is not a stacked dialog). */
  let importing = $state(false);
  let recent = $state<RecentMail[] | null>(null);

  const ROW_HEIGHT = 50;
  const GROUP_HEIGHT = 26;
  const NO_HEIGHTS: ReadonlyMap<string, number> = new Map();
  let measured = $state.raw<ReadonlyMap<string, number>>(NO_HEIGHTS);

  const country = $derived(contacts.settings.defaultCountry);
  const shown = $derived(searchContacts(contacts.book.contacts, query));
  /** Without a search the list is grouped; a search shows its matches in rank order, without headers. */
  const sections = $derived<ListSection[]>(
    query.trim()
      ? [{ key: "results", kind: "letter", rows: shown }]
      : listSections(contacts.book.contacts, { favorites: contacts.favorites, frequency: contacts.book.frequency }),
  );
  const items = $derived(flattenSections(sections, sectionTitle));
  /** Every row in the order the arrows walk them, with its index inside `items` for off-screen reveal. */
  const flat = $derived.by(() => {
    const rows: { row: Contact; itemIndex: number }[] = [];
    items.forEach((item, itemIndex) => {
      if (item.kind === "row") rows.push({ row: item.row, itemIndex });
    });
    return rows;
  });
  const offsets = $derived(layoutOffsets(items, measured, { row: ROW_HEIGHT, group: query.trim() ? 0 : GROUP_HEIGHT }));
  const range = $derived(visibleRange(offsets, scrollTop, viewportHeight, OVERSCAN_ITEMS));
  const windowed = $derived(windowSections(items, offsets, range.start, range.end));
  const index = $derived(Math.min(cursor, Math.max(flat.length - 1, 0)));
  const selected = $derived(contacts.book.contacts.find((c) => c.id === selectedId) ?? flat[index]?.row ?? null);
  const selectedAddress = $derived(selected ? primaryAddress(selected) : null);
  const failure = $derived(contacts.failure);
  const unreadable = $derived(failure?.detail === "unreadable");
  const editing = $derived(contacts.editor);

  $effect(() => {
    void contacts.ensureLoaded();
    void tick().then(() => searchEl?.focus());
  });

  $effect(() => {
    const el = listEl;
    if (!el) return;
    viewportHeight = el.clientHeight;
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      viewportHeight = el.clientHeight;
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  $effect(() => {
    // Measure rendered rows and sticky headers so spacers stay accurate for contacts with or without emails.
    void windowed;
    const el = listEl;
    if (!el) return;
    const current = untrack(() => measured);
    const found = new SvelteMap<string, number>();
    const record = (key: string, node: Element | null | undefined) => {
      const height = node?.getBoundingClientRect().height ?? 0;
      if (height > 0 && current.get(key) !== height) found.set(key, height);
    };
    const heads = el.querySelectorAll<HTMLElement>("li.letter");
    windowed.sections.forEach((section, i) => {
      if (!query.trim()) record(section.group.key, heads[i]);
      for (const item of section.rows) record(item.key, document.getElementById(`${uid}-row-${item.rowIndex - 1}`));
    });
    if (found.size) measured = new SvelteMap([...current, ...found]);
  });

  $effect(() => {
    // Reset scroll position when a new search starts so results begin at the top.
    void query;
    scrollTop = 0;
    if (listEl) listEl.scrollTop = 0;
  });

  $effect(() => {
    // Keep the active row in view while arrows move through a long virtualized list.
    if (!flat.length) return;
    const rowEl = document.getElementById(`${uid}-row-${index}`);
    if (rowEl) {
      rowEl.scrollIntoView({ block: "nearest" });
      return;
    }
    const el = listEl;
    const entry = flat[index];
    if (!el || !entry) return;
    const top = scrollTopToReveal(offsets, entry.itemIndex, el.scrollTop, el.clientHeight, query.trim() ? 0 : GROUP_HEIGHT);
    if (top !== el.scrollTop) {
      el.scrollTop = top;
      scrollTop = el.scrollTop;
    }
  });

  // The latest mail from the selected person, read from the account's cache through the search (not from the
  // network list). Each message opens in its own window, as in the main list.
  $effect(() => {
    const email = selectedAddress?.email;
    recent = null;
    if (!email) {
      recent = [];
      return;
    }
    let live = true;
    void api
      .searchAll(email, toFilters({ ...defaultOptions(), scope: "inboxes" }), "inboxes")
      .then((page) => {
        if (!live) return;
        // A message needs its folder's UIDVALIDITY to be opened; without it the server cannot be asked for it.
        const hits = page.messages.flatMap((m) => {
          if (m.uidValidity === null || !m.from.some((a) => a.email.trim().toLowerCase() === email.toLowerCase())) return [];
          return [{ ...m, id: `${m.accountId}/${m.folder}/${m.uidValidity}/${m.uid}`, uidValidity: m.uidValidity }];
        });
        recent = recentFrom(hits, email, 3).map((m) => ({
          id: m.id,
          subject: m.subject,
          date: m.date,
          open: () => void api.openMessageWindow({ accountId: m.accountId, folder: m.folder, uidValidity: m.uidValidity, uid: m.uid }),
        }));
      })
      .catch(() => {
        if (live) recent = [];
      });
    return () => {
      live = false;
    };
  });

  onMount(() => {
    // Listening before the window announces itself: the main window's pending action goes out on `ready`.
    let alive = true;
    const onleave = () => announceContactsWindow("gone");
    window.addEventListener("pagehide", onleave);
    // The book is loaded first, so a person asked for is found; then the window is ready.
    void contacts.ensureLoaded().finally(() => {
      if (alive) announceContactsWindow("ready");
    });
    const stop = onContactsAction((action) => {
      if (action.kind === "search") {
        query = action.query;
        cursor = 0;
      } else if (action.kind === "show") {
        const email = action.address.email.toLowerCase();
        const found = contacts.book.contacts.find((c) => c.emails.some((e) => e.value.trim().toLowerCase() === email));
        if (found) {
          contacts.requestLeave(() => {
            selectedId = found.id;
            query = "";
            cursor = 0;
            if (contacts.editor) contacts.closeEditor();
          });
        } else {
          query = action.address.email;
          cursor = 0;
        }
      }
    });
    return () => {
      alive = false;
      stop();
      window.removeEventListener("pagehide", onleave);
      onleave();
    };
  });

  /** Selects the row at `i`. Another person while a form has unsaved changes waits for the dialog's answer. */
  function choose(i: number) {
    const row = flat[i]?.row;
    if (!row) return;
    if (selectedId === row.id) {
      cursor = i;
      return;
    }
    contacts.requestLeave(() => {
      cursor = i;
      selectedId = row.id;
      if (contacts.editor) contacts.closeEditor();
    });
  }

  function onsearchkeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!flat.length) return;
      choose(event.key === "ArrowDown" ? Math.min(index + 1, flat.length - 1) : Math.max(index - 1, 0));
    } else if (event.key === "Enter") {
      event.preventDefault();
      choose(index);
    } else if (event.key === "Escape" && query) {
      // Clears the search; with nothing typed, Escape belongs to the window.
      event.preventDefault();
      event.stopPropagation();
      query = "";
      cursor = 0;
    }
  }

  /** Typing with focus on the page or on the list starts a search; "/" only moves focus there. */
  function typeToSearch(event: KeyboardEvent) {
    if (importing || resetting || contacts.editor || !searchEl || !rootEl) return;
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key.length !== 1) return;
    const target = event.target as HTMLElement | null;
    if (!target || !(target === document.body || rootEl.contains(target))) return;
    if (target.closest("input, textarea, select, button, [contenteditable]")) return;
    event.preventDefault();
    if (event.key !== "/") query += event.key;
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

  async function exportAll(version: VcardVersion) {
    exporting = true;
    try {
      const result = await contacts.exportVcf(null, version);
      if (result) toasts.success(tp("contacts.export.done", result.written));
      confirmingExport = null;
    } catch (e) {
      toasts.error(t("contacts.export.failed", { reason: userMessage(e) }));
    } finally {
      exporting = false;
    }
  }

  const moreItems: MenuItem[] = [
    { label: t("contacts.import.menu"), icon: "upload", run: () => (importing = true) },
    { label: t("contacts.export.v40"), icon: "download", run: () => (confirmingExport = "4.0") },
    { label: t("contacts.export.v30"), icon: "download", run: () => (confirmingExport = "3.0") },
    { label: t("contacts.reset.action"), icon: "trash", danger: true, separator: true, run: () => (resetting = true) },
  ];

  /** A row's quick actions: write (the main window composes) and call the first number, when there is one. */
  function quickWrite(event: MouseEvent, row: Contact) {
    event.stopPropagation();
    const address = primaryAddress(row);
    if (address) sendContactsAction({ kind: "write", address });
  }

  function quickCall(event: MouseEvent, row: Contact) {
    event.stopPropagation();
    const first = phoneEntries(row, country).find((p) => p.tel);
    if (first?.tel) void openCallLink(first.tel);
  }

  /** The address a row shows while searching: the one the query matched, else the principal one. */
  function shownMail(row: Contact, q: string) {
    return q.trim() ? matchedAddress(row, q) : null;
  }

  function hasCall(row: Contact): boolean {
    return phoneEntries(row, country).some((p) => p.tel);
  }

  function sectionTitle(section: ListSection): string {
    if (section.kind === "favorites") return t("contacts.group.favorites");
    if (section.kind === "frequent") return t("contacts.group.frequent");
    return section.key;
  }
</script>

<svelte:window onkeydown={typeToSearch} />

<div class="contacts" bind:this={rootEl}>
  {#if importing}
    <ImportWizard onclose={() => (importing = false)} />
  {:else if failure}
    <div class="notice" role="alert">
      <Icon name="alert" size={22} />
      <p class="title">{t("contacts.unreadable.title")}</p>
      <p class="detail">{unreadable ? t("contacts.unreadable.body") : failure.message}</p>
      {#if unreadable}
        <button class="btn danger" type="button" onclick={() => (resetting = true)}>{t("contacts.reset.action")}</button>
      {/if}
    </div>
  {:else}
    <div class="toolbar">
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
          aria-expanded={flat.length > 0}
          aria-controls="{uid}-list"
          aria-activedescendant={flat.length ? `${uid}-row-${index}` : undefined}
          autocomplete="off"
          spellcheck="false"
          oninput={() => (cursor = 0)}
          onkeydown={onsearchkeydown}
        />
        {#if query}
          <button class="clear" type="button" aria-label={t("contacts.clearSearch")} title={t("contacts.clearSearch")} onclick={() => { query = ""; cursor = 0; searchEl?.focus(); }}><Icon name="x" size={12} /></button>
        {:else}
          <kbd aria-hidden="true">/</kbd>
        {/if}
      </label>
      <button class="icon-btn" type="button" aria-label={t("contacts.new")} title={t("contacts.new")} onclick={() => contacts.requestLeave(() => contacts.openEditor(null))}><Icon name="plus" size={18} /></button>
      <button class="icon-btn" type="button" aria-label={t("contacts.action.more")} title={t("contacts.action.more")} aria-haspopup="menu" disabled={exporting} onclick={(e) => (moreMenu = { x: e.clientX, y: e.clientY })}><Icon name="more" size={18} /></button>
    </div>

    <div class={["panes", contacts.loaded && contacts.book.contacts.length === 0 && !editing && "solo"]}>
      <div class="list-pane">
        {#if !contacts.loaded}
          <ul class="list skeleton" aria-label={t("contacts.loading")} aria-busy="true">
            {#each [0, 1, 2, 3, 4, 5, 6] as n (n)}
              <li class="row" aria-hidden="true"><span class="sk-avatar"></span><span class="sk-lines"><span></span><span></span></span></li>
            {/each}
          </ul>
        {:else if contacts.book.contacts.length === 0}
          <div class="empty">
            <svg width="96" height="72" viewBox="0 0 96 72" aria-hidden="true">
              <rect x="14" y="10" width="68" height="52" rx="8" fill="var(--surface-sunken)" stroke="var(--border-default)" />
              <circle cx="38" cy="32" r="8" fill="var(--selection-rest)" stroke="var(--selection-edge)" />
              <path d="M26 50c2-6 6-8 12-8s10 2 12 8" fill="none" stroke="var(--selection-edge)" stroke-width="2" stroke-linecap="round" />
              <path d="M60 28h12M60 36h12M60 44h8" stroke="var(--border-strong)" stroke-width="2" stroke-linecap="round" />
            </svg>
            <p class="title">{t("contacts.empty.title")}</p>
            <p class="body">{t("contacts.empty.body")}</p>
            <button class="btn primary" type="button" onclick={() => contacts.openEditor(null)}><Icon name="plus" size={14} /> {t("contacts.new")}</button>
            <button class="btn" type="button" onclick={() => (importing = true)}><Icon name="upload" size={14} /> {t("contacts.import.menu")}</button>
          </div>
        {:else if flat.length === 0}
          <div class="empty">
            <svg width="96" height="72" viewBox="0 0 96 72" aria-hidden="true">
              <circle cx="44" cy="34" r="20" fill="var(--surface-sunken)" stroke="var(--border-default)" stroke-width="2" />
              <path d="M58 48l14 14" stroke="var(--border-strong)" stroke-width="3" stroke-linecap="round" />
              <path d="M36 34h16M44 26v16" stroke="var(--border-strong)" stroke-width="2" stroke-linecap="round" opacity="0.5" />
            </svg>
            <p class="title">{t("contacts.noMatch.title", { query })}</p>
            <p class="body">{t("contacts.noMatch.body")}</p>
            <button class="btn" type="button" onclick={() => { query = ""; cursor = 0; }}>{t("contacts.noMatch.clear")}</button>
          </div>
        {:else}
          <p class="count" aria-live="polite">{query ? tp("contacts.count.matching", shown.length) : tp("contacts.count.all", contacts.book.contacts.length)}</p>
          <ul
            bind:this={listEl}
            id="{uid}-list"
            class="list"
            role="listbox"
            aria-label={t("contacts.listLabel")}
            onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
            use:scrollEdge
          >
            {#if windowed.leading > 0}<li class="spacer" role="presentation" style:height="{windowed.leading}px" aria-hidden="true"></li>{/if}
            {#each windowed.sections as section (section.group.key)}
              {#if !query}
                <li class="letter" role="presentation" aria-hidden="true">{section.group.label}</li>
              {/if}
              {#if section.padBefore > 0}<li class="spacer" role="presentation" style:height="{section.padBefore}px" aria-hidden="true"></li>{/if}
              {#each section.rows as item (item.key)}
                {@const row = item.row}
                {@const at = item.rowIndex - 1}
                {@const address = primaryAddress(row)}
                {@const isSelected = row.id === selected?.id && at === index}
                <!-- svelte-ignore a11y_click_events_have_key_events -- the search field owns the keyboard (arrows move, Enter selects) -->
                <li id="{uid}-row-{at}" role="option" aria-selected={isSelected} class={["row", isSelected && "selected"]} onclick={() => choose(at)}>
                  <Avatar name={row.displayName} email={address?.email ?? ""} size={32} contact={row} />
                  <span class="who">
                    <span class="name">{#each highlightSegments(row.displayName, query) as seg, k (k)}{#if seg.hit}<mark>{seg.text}</mark>{:else}{seg.text}{/if}{/each}{#if row.favorite}<Icon name="star" size={11} filled />{/if}</span>
                    {#if address}<span class="mail"><span class="addr">{#each highlightSegments(shownMail(row, query)?.email ?? address.email, query) as seg, k (k)}{#if seg.hit}<mark>{seg.text}</mark>{:else}{seg.text}{/if}{/each}</span>{#if row.emails.length > 1}<span class="more">{t("contacts.more.emails", { n: row.emails.length - 1 })}</span>{/if}</span>{/if}
                  </span>
                  <span class="quick">
                    {#if address}<button class="tool" type="button" tabindex="-1" aria-label={t("contacts.card.write")} title={t("contacts.card.write")} onclick={(e) => quickWrite(e, row)}><Icon name="compose" size={14} /></button>{/if}
                    {#if hasCall(row)}<button class="tool" type="button" tabindex="-1" aria-label={t("contacts.action.call")} title={t("contacts.action.call")} onclick={(e) => quickCall(e, row)}><Icon name="phone" size={14} /></button>{/if}
                  </span>
                </li>
              {/each}
              {#if section.padAfter > 0}<li class="spacer" role="presentation" style:height="{section.padAfter}px" aria-hidden="true"></li>{/if}
            {/each}
            {#if windowed.trailing > 0}<li class="spacer" role="presentation" style:height="{windowed.trailing}px" aria-hidden="true"></li>{/if}
          </ul>
        {/if}
      </div>

      <div class="detail-pane" aria-live="polite">
        {#if editing}
          {#key editing.id ?? "new"}
            <ContactEditor
              inline
              contactId={editing.id}
              prefill={editing.prefill}
              onclose={() => contacts.closeEditor()}
              onsaved={(saved) => {
                selectedId = saved.id;
                query = "";
              }}
            />
          {/key}
        {:else if selected}
          <ContactDetail address={selectedAddress} contact={selected} remote {recent} />
        {:else if contacts.loaded && contacts.book.contacts.length > 0}
          <div class="pick"><Icon name="contactsEmpty" size={36} /><p>{t("contacts.pick")}</p></div>
        {/if}
      </div>
    </div>
  {/if}
</div>

{#if moreMenu}
  <Menu x={moreMenu.x} y={moreMenu.y} label={t("contacts.action.more")} items={moreItems} onclose={() => (moreMenu = null)} />
{/if}

{#if confirmingExport}
  {@const version = confirmingExport}
  <ConfirmDialog
    title={`${t("contacts.export.action")} (${version === "4.0" ? t("contacts.export.v40") : t("contacts.export.v30")})`}
    message={t("contacts.export.hint")}
    confirmLabel={t("contacts.export.action")}
    busy={exporting}
    onconfirm={() => void exportAll(version)}
    oncancel={() => (confirmingExport = null)}
  />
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
  .contacts { display: flex; flex-direction: column; gap: var(--space-3); min-height: 0; flex: 1 1 auto; padding: 0 var(--space-4) var(--space-4); box-sizing: border-box; color: var(--text-primary); }
  .toolbar { display: flex; align-items: center; gap: var(--space-2); }
  .search { display: flex; flex: 1; align-items: center; gap: 8px; min-width: 0; height: 36px; padding: 0 10px; border: 1px solid var(--border-default); border-radius: var(--radius-md); background: var(--surface-base); color: var(--text-secondary); transition: border-color var(--dur-fast) var(--ease); }
  .search:focus-within { border-color: var(--border-focus); }
  .search input { flex: 1; min-width: 0; height: 100%; border: 0; outline: 0; background: transparent; color: var(--text-primary); font: inherit; font-size: var(--text-md); }
  /* The field has its own clear button; the browser's native one would show twice. */
  .search input::-webkit-search-cancel-button { display: none; appearance: none; }
  .search input::placeholder { color: var(--text-placeholder); }
  .search kbd { flex: none; padding: 0 5px; border: 1px solid var(--border-default); border-radius: var(--radius-sm); color: var(--text-secondary); font: inherit; font-size: var(--text-xs); }
  .clear { display: grid; place-items: center; width: 22px; height: 22px; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--text-secondary); cursor: pointer; }
  .clear:hover { background: var(--action-quiet-hover); color: var(--text-primary); }
  .icon-btn { display: grid; place-items: center; flex: none; width: 36px; height: 36px; padding: 0; border: 1px solid var(--border-default); border-radius: var(--radius-md); background: var(--surface-raised); color: var(--text-primary); cursor: pointer; transition: background var(--dur-fast) var(--ease); }
  .icon-btn:hover { background: var(--action-secondary-hover); }
  .icon-btn:disabled { opacity: 0.5; cursor: default; }
  .search:focus-within, .icon-btn:focus-visible, .clear:focus-visible, .row:focus-visible, .tool:focus-visible { outline: 2px solid var(--border-focus); outline-offset: 1px; }
  .panes { display: grid; grid-template-columns: minmax(260px, 340px) minmax(0, 1fr); gap: var(--space-4); min-height: 0; flex: 1; }
  /* With no contacts yet, and none being written, there is no detail to show: the empty state takes the whole window. */
  .panes.solo { grid-template-columns: minmax(0, 1fr); }
  .panes.solo .list-pane { align-items: center; justify-content: center; }
  .panes.solo .empty { flex: 1; justify-content: center; }
  .panes.solo .detail-pane { display: none; }
  .list-pane { display: flex; flex-direction: column; gap: var(--space-2); min-height: 0; }
  .count { margin: 0; padding: 0 2px; font-size: var(--text-xs); color: var(--text-secondary); }
  .list { list-style: none; margin: 0; padding: 0 0 var(--space-2); width: 100%; box-sizing: border-box; flex: 1; min-height: 0; overflow-y: auto; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--surface-base); }
  .spacer { margin: 0; padding: 0; pointer-events: none; }
  /* Sticky letter headers: they stay on top while their rows scroll under them. */
  .letter { position: sticky; top: 0; z-index: 1; padding: 6px 12px 4px; background: var(--surface-subtle); font-size: var(--text-xs); font-weight: 600; letter-spacing: 0.04em; color: var(--text-secondary); text-transform: uppercase; }
  .row { position: relative; display: flex; align-items: center; gap: var(--space-3); padding: 6px 10px; min-width: 0; cursor: pointer; transition: background var(--dur-fast) var(--ease); }
  .row:hover { background: var(--selection-hover); }
  .row.selected { background: var(--selection-rest); box-shadow: inset 3px 0 0 var(--selection-edge); }
  .who { display: flex; flex-direction: column; min-width: 0; flex: 1; }
  .name { display: flex; align-items: center; gap: 4px; min-width: 0; font-weight: 600; font-size: var(--text-md); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .name :global(svg) { flex: none; color: var(--data-flagged); }
  .mail { display: flex; align-items: center; min-width: 0; font-size: var(--text-sm); color: var(--text-secondary); }
  .mail .addr { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mail .more { flex: none; margin-inline-start: 6px; padding: 0 5px; border-radius: 999px; background: var(--surface-raised); font-size: var(--text-xs); font-weight: 600; }
  mark { background: var(--selection-active); color: inherit; border-radius: 2px; }
  .quick { display: inline-flex; gap: 2px; opacity: 0; transition: opacity var(--dur-fast) var(--ease); }
  .row:hover .quick, .row:focus-within .quick, .row.selected .quick { opacity: 1; }
  .tool { display: grid; place-items: center; width: 26px; height: 26px; padding: 0; border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--text-secondary); cursor: pointer; }
  .tool:hover { background: var(--surface-raised); color: var(--text-primary); }
  .detail-pane { display: flex; flex-direction: column; min-width: 0; min-height: 0; overflow: hidden; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--surface-base); }
  .detail-pane > :global(*) { min-height: 0; }
  .detail-pane > :global(.detail) { overflow-y: auto; padding: var(--space-5); box-sizing: border-box; flex: 1; }
  .detail-pane > :global(.editor) { flex: 1; }
  .empty, .notice { display: flex; flex-direction: column; align-items: center; gap: var(--space-2); padding: var(--space-6) var(--space-4); text-align: center; color: var(--text-secondary); }
  .empty .title, .notice .title { margin: 0; color: var(--text-primary); font-weight: 600; }
  .empty .body, .notice .detail { margin: 0; font-size: var(--text-sm); max-width: 36ch; overflow-wrap: anywhere; }
  .pick { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: var(--space-2); flex: 1; padding: var(--space-6); color: var(--text-secondary); }
  .pick p { margin: 0; }
  .notice { align-items: flex-start; border: 1px dashed var(--border-default); border-radius: var(--radius-md); text-align: left; }
  /* Skeleton rows while the book loads; no motion when the user asks for less. */
  .skeleton .row { cursor: default; }
  .skeleton .row:hover { background: transparent; }
  .sk-avatar { flex: none; width: 32px; height: 32px; border-radius: 50%; background: var(--skeleton); }
  .sk-lines { display: flex; flex-direction: column; gap: 6px; flex: 1; }
  .sk-lines span { display: block; height: 10px; border-radius: var(--radius-sm); background: var(--skeleton); }
  .sk-lines span:first-child { width: 55%; }
  .sk-lines span:last-child { width: 80%; height: 8px; }
  @media (prefers-reduced-motion: reduce) { .row, .quick, .icon-btn, .search { transition: none; } }
  @media (max-width: 760px) {
    .panes { grid-template-columns: 1fr; }
  }
</style>
