<script lang="ts">
  import { api } from "#lib/api";
  import { folderLabel, senderLabel } from "#lib/format";
  import { t, tp } from "#lib/i18n";
  import { userMessage } from "#lib/errors";
  import { getListErrorMeta } from "#lib/mail/list";
  import { QUICK_FILTERS, type QuickFilter } from "#lib/list-actions";
  import { setLastCategory } from "#lib/settings-nav";
  import { mail } from "#lib/store.svelte";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { highlightSegments } from "#lib/contacts/list";
  import { sendWhenContactsReady } from "#lib/contacts/window-bridge";
  import Avatar from "./Avatar.svelte";
  import { matchedAddress, matchingRows, searchContacts } from "#lib/contacts/rank";
  import { activeFilterCount, MAX_SEARCH_RESULTS, type SearchOptions } from "#lib/search-all";
  import type { SearchScope } from "#lib/types";
  import { ui } from "#lib/ui.svelte";
  import Icon from "./Icon.svelte";
  import QuickFilters from "./QuickFilters.svelte";
  import RateLimitBanner from "./RateLimitBanner.svelte";
  import SearchFilters from "./SearchFilters.svelte";
  import SelectionToolbar from "./SelectionToolbar.svelte";

  interface Props {
    searchInput?: HTMLInputElement;
    query: string;
    options: SearchOptions;
    filtersOpen: boolean;
    inPane?: boolean;
    onsearch: () => void;
    onreset: () => void;
    onscope: (scope: SearchScope) => void;
    onclear: () => void;
  }
  let {
    searchInput = $bindable(),
    query = $bindable(),
    options = $bindable(),
    filtersOpen = $bindable(),
    inPane = false,
    onsearch,
    onreset,
    onscope,
    onclear,
  }: Props = $props();

  let searchBox = $state<HTMLDivElement>();
  let focusedSearch = $state(false);
  const uid = $props.id();
  const contactHits = $derived(query.trim() ? searchContacts(contacts.book.contacts, query).slice(0, 5) : []);
  const messageHits = $derived(query.trim() ? matchingRows(mail.list.messages, query).slice(0, 5) : []);
  /** The dropdown's rows in keyboard order: contacts first, then messages. -1 means none is highlighted. */
  let hitIndex = $state(-1);
  const dropdownOpen = $derived(focusedSearch && (contactHits.length > 0 || messageHits.length > 0));
  $effect(() => {
    void query;
    hitIndex = -1;
  });

  /** Opens the contacts window on everything typed (it shows every match, not the five of this list). */
  async function showAllContacts() {
    focusedSearch = false;
    await contacts.openWindow();
    // Held until the window announces that it is listening (at once when it is already open).
    sendWhenContactsReady({ kind: "search", query });
  }

  const folder = $derived(mail.currentFolder);
  const filterCount = $derived(mail.list.unified ? activeFilterCount(options) : mail.selection.quickFilter === "all" ? 0 : 1);
  const filtered = $derived(mail.selection.quickFilter !== "all");
  const quickLabel = (f: QuickFilter) =>
    f === "all" ? t("messageList.bar.filterAll") : f === "unread" ? t("unified.title.unseen") : f === "flagged" ? t("unified.title.flagged") : t("messageList.bar.filterAttachments");
  const accountLabel = (id: string | undefined) => {
    const a = mail.accounts.find(id);
    return a ? a.email : "";
  };
  const primaryFailure = $derived(mail.list.unifiedFailures[0]);
  const unifiedHostPausedOnly = $derived(
    mail.list.unified &&
      mail.list.unifiedFailures.length > 0 &&
      mail.list.unifiedFailures.every((f) => f.kind === "host_paused"),
  );
  const showUnifiedBanner = $derived(
    Boolean(mail.list.unified && primaryFailure) && !(inPane && mail.list.messages.length === 0),
  );
  const listErrorMeta = $derived(getListErrorMeta(mail.list));
  const syncHostPaused = $derived(Boolean(mail.list.syncError) && listErrorMeta?.kind === "host_paused");
  const listHostPaused = $derived(Boolean(mail.list.listError) && listErrorMeta?.kind === "host_paused");
  const currentAccountRateLimit = $derived(
    !mail.list.unified && mail.list.current
      ? (mail.accounts.rateLimited[mail.list.current.accountId] ?? null)
      : null,
  );
  const unifiedRateLimits = $derived(
    mail.list.unified
      ? Object.entries(mail.accounts.rateLimited).filter(([, until]) => typeof until === "number" && until > 0)
      : [],
  );
  const retryMinutes = $derived(
    primaryFailure && primaryFailure.kind !== "auth" && primaryFailure.retryAfter && primaryFailure.retryAfter > 0
      ? Math.max(1, Math.ceil(primaryFailure.retryAfter / 60))
      : null,
  );
  const syncRetryMinutes = $derived(
    syncHostPaused && listErrorMeta?.retryAfter && listErrorMeta.retryAfter > 0
      ? Math.max(1, Math.ceil(listErrorMeta.retryAfter / 60))
      : null,
  );

  function clampRetrySeconds(seconds: number | undefined): number | null {
    if (typeof seconds !== "number" || !Number.isFinite(seconds) || seconds <= 0) return null;
    return Math.min(Math.max(seconds, 5), 900);
  }

  const autoRetrySeconds = $derived.by(() => {
    if (unifiedHostPausedOnly) {
      const waits = mail.list.unifiedFailures
        .map((f) => clampRetrySeconds(f.retryAfter))
        .filter((s): s is number => s !== null);
      return waits.length ? Math.min(...waits) : null;
    }
    if (!mail.list.unified && (syncHostPaused || listHostPaused)) {
      return clampRetrySeconds(listErrorMeta?.retryAfter);
    }
    return null;
  });

  $effect(() => {
    const seconds = autoRetrySeconds;
    void mail.list.listToken;
    void mail.list.unified;
    void mail.list.current?.accountId;
    void mail.list.current?.folder;
    if (seconds === null) return;
    const timer = setTimeout(() => {
      if (!mail.list.listLoading) void mail.refresh();
    }, seconds * 1000);
    return () => clearTimeout(timer);
  });

  async function retryBar() {
    if (mail.list.unified) {
      const ids = [
        ...new Set(
          mail.list.unifiedFailures
            .filter((f) => !(f.kind === "host_paused" && (f.retryAfter ?? 0) > 0))
            .map((f) => f.accountId),
        ),
      ];
      await Promise.allSettled(ids.map((id) => api.retryAccount(id)));
    } else if (mail.list.current && !(syncHostPaused && (listErrorMeta?.retryAfter ?? 0) > 0)) {
      await api.retryAccount(mail.list.current.accountId).catch(() => {});
    }
    await mail.refresh();
  }

  function editAccounts() {
    setLastCategory("accounts");
    ui.settingsOpen = true;
  }

  function onWindowPointerDown(event: PointerEvent) {
    if (filtersOpen && !searchBox?.contains(event.target as Node)) filtersOpen = false;
  }

  /** ↑/↓ walk the dropdown (contacts, then messages); Enter opens the highlighted row, or searches. */
  function onSearchKey(event: KeyboardEvent) {
    const count = contactHits.length + messageHits.length;
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && dropdownOpen) {
      event.preventDefault();
      hitIndex = event.key === "ArrowDown" ? Math.min(hitIndex + 1, count - 1) : Math.max(hitIndex - 1, -1);
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (dropdownOpen && hitIndex >= 0 && hitIndex < contactHits.length) {
        const address = matchedAddress(contactHits[hitIndex], query);
        if (address) contacts.openCard(address, searchBox?.querySelector<HTMLElement>(`[data-hit="${hitIndex}"]`) ?? null, true);
      } else if (dropdownOpen && hitIndex >= contactHits.length) {
        const row = messageHits[hitIndex - contactHits.length];
        query = "";
        focusedSearch = false;
        void mail.open(row.id);
      } else {
        onsearch();
      }
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (query || mail.list.searchActive) onclear();
      else (event.currentTarget as HTMLInputElement).blur();
    }
  }
</script>

<svelte:window onpointerdown={onWindowPointerDown} />

{#if mail.selection.selected.size}
  <!-- The selection toolbar replaces the header in place. -->
  <SelectionToolbar />
{:else}
  <header class="toolbar" data-tauri-drag-region>
    <h1 class="title" data-tauri-drag-region title={mail.list.unified ? undefined : mail.currentAccount?.email}>{mail.list.unified ? mail.unifiedTitle : folder ? folderLabel(folder) : t("messageList.bar.mail")}</h1>
    <div class="searchbox" bind:this={searchBox}>
      <div class="search">
        <Icon name="search" size={15} />
        <input
          bind:this={searchInput}
          bind:value={query}
          type="search"
          placeholder={mail.list.unified ? t("messageList.bar.searchAll") : t("messageList.bar.search")}
          aria-label={mail.list.unified ? t("messageList.bar.searchAllLabel") : t("messageList.bar.searchFolderLabel")}
          spellcheck="false"
          disabled={!mail.list.current && !mail.list.unified}
          onkeydown={onSearchKey}
          onfocus={() => (focusedSearch = true)}
          onblur={() => (focusedSearch = false)}
        />
        {#if query || mail.list.searchActive}
          <button class="clear" type="button" aria-label={t("messageList.clearSearch")} onclick={onclear}><Icon name="x" size={14} /></button>
        {:else}
          <kbd aria-hidden="true">/</kbd>
        {/if}
      </div>
      {#if focusedSearch && (contactHits.length || messageHits.length)}
        <!-- While typing: the address book first, then the messages already in this list (no server call). -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- the buttons inside are the keyboard path; the press handler only keeps the search field focused -->
        <div class="suggest" role="region" aria-label={t("search.suggestions")} onmousedown={(e) => e.preventDefault()}>
          {#if contactHits.length}
            <div class="group" role="group" aria-labelledby="{uid}-contacts">
              <div class="group-head">
                <h3 id="{uid}-contacts">{t("search.contacts")}</h3>
                <button class="all" type="button" onclick={() => void showAllContacts()}>{t("search.seeAll")}</button>
              </div>
              {#each contactHits as person, i (person.id)}
                {@const address = matchedAddress(person, query)}
                <button class={["hit", "person", hitIndex === i && "active"]} type="button" data-hit={i} onmouseenter={() => (hitIndex = i)} onclick={(e) => { if (address) contacts.openCard(address, e.currentTarget, e.detail === 0); }} disabled={!address}>
                  <Avatar name={person.displayName} email={address?.email ?? ""} size={26} contact={person} />
                  <span class="who">
                    <span class="hit-name">{#each highlightSegments(person.displayName, query) as seg, k (k)}{#if seg.hit}<mark>{seg.text}</mark>{:else}{seg.text}{/if}{/each}</span>
                    {#if address}<span class="hit-sub">{#each highlightSegments(address.email, query) as seg, k (k)}{#if seg.hit}<mark>{seg.text}</mark>{:else}{seg.text}{/if}{/each}</span>{/if}
                  </span>
                </button>
              {/each}
            </div>
          {/if}
          {#if messageHits.length}
            <div class="group" role="group" aria-labelledby="{uid}-messages">
              <div class="group-head">
                <h3 id="{uid}-messages">{t("search.messages")}</h3>
                <button class="all" type="button" onclick={() => { focusedSearch = false; onsearch(); }}>{t("search.seeAll")}</button>
              </div>
              {#each messageHits as row, j (row.id)}
                <button class={["hit", hitIndex === contactHits.length + j && "active"]} type="button" onmouseenter={() => (hitIndex = contactHits.length + j)} onclick={() => { query = ""; focusedSearch = false; void mail.open(row.id); }}>
                  <span class="hit-name">{row.subject || t("message.noSubject")}</span>
                  <span class="hit-sub">{senderLabel(contacts.resolveAddresses(row.from))}</span>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
      {#if mail.list.unified && filtersOpen}
        <SearchFilters bind:options onsearch={onsearch} onreset={onreset} onscope={onscope} onclose={() => (filtersOpen = false)} />
      {:else if !mail.list.unified && filtersOpen}
        <div id="search-filters" class="quick-pop" role="dialog" aria-label={t("messageList.bar.filterLabel")}>
          {#each QUICK_FILTERS as f (f)}
            <button type="button" class={["pop-item", mail.selection.quickFilter === f && "on"]} aria-pressed={mail.selection.quickFilter === f} onclick={() => { mail.setQuickFilter(f); filtersOpen = false; }}>{quickLabel(f)}</button>
          {/each}
        </div>
      {/if}
    </div>
    <button
      class={["icon-btn", "filters-btn", filterCount > 0 && "on"]}
      type="button"
      aria-haspopup="dialog"
      aria-expanded={filtersOpen}
      aria-controls="search-filters"
      title={t("messageList.bar.filters")}
      aria-label={filterCount ? t("messageList.bar.filtersCount", { count: filterCount }) : t("messageList.bar.filters")}
      onclick={() => (filtersOpen = !filtersOpen)}
    >
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 5h16l-6 8v6l-4-2v-4z" /></svg>{#if filterCount}<span class="fcount num">{filterCount}</span>{/if}
    </button>
    <button
      class="icon-btn"
      type="button"
      aria-label={mail.list.listLoading ? t("messageList.bar.syncing") : t("messageList.bar.refresh")}
      title={mail.list.listLoading ? t("messageList.bar.syncing") : t("messageList.bar.refresh")}
      aria-busy={mail.list.listLoading ? "true" : "false"}
      disabled={!mail.list.current && !mail.list.unified}
      onclick={() => { if (!mail.list.listLoading) mail.refresh(); }}
    >
      <span class={["spin-wrap", mail.list.listLoading && "spinning"]}><Icon name="refresh" /></span>
    </button>
  </header>
{/if}

<QuickFilters />

{#if currentAccountRateLimit !== null}
  <RateLimitBanner retryAtMs={currentAccountRateLimit} />
{/if}

{#each unifiedRateLimits as [accountId, retryAtMs] (accountId)}
  <RateLimitBanner {retryAtMs} account={accountLabel(accountId) || accountId} />
{/each}

{#if showUnifiedBanner && primaryFailure}
  <div class={["banner", unifiedHostPausedOnly ? "calm" : "warn"]} role="alert">
    {t("messageList.bar.unifiedFailed")} {mail.list.unifiedFailures
      .map((f) => accountLabel(f.accountId) || f.accountId)
      .join(", ")}: {#if primaryFailure.kind === "auth"}{t("messageList.bar.checkPassword")}
      <button class="link" type="button" onclick={editAccounts}>{t("common.edit")}</button>
    {:else}{userMessage(primaryFailure)}{#if retryMinutes !== null} · {t("messageList.bar.nextAttemptIn", { minutes: retryMinutes })}{/if}
      <button class="link" type="button" onclick={() => void retryBar()}>{t("messageList.bar.retry")}</button>
    {/if}
  </div>
{/if}

{#if mail.list.syncError && !(syncHostPaused && currentAccountRateLimit !== null)}
  {#if syncHostPaused}
    <div class="banner calm" role="status">
      {mail.list.syncError}{#if syncRetryMinutes !== null} · {t("messageList.bar.nextAttemptIn", { minutes: syncRetryMinutes })}{/if}
      <button class="link" type="button" onclick={() => void retryBar()}>{t("messageList.bar.retry")}</button>
    </div>
  {:else}
    <div class="banner" role="alert">
      {t("messageList.bar.syncFailed")} {mail.list.syncError}
      <button class="link" type="button" onclick={() => void retryBar()}>{t("messageList.bar.retry")}</button>
    </div>
  {/if}
{/if}

{#if filtered && !mail.list.listLoading && !mail.list.listError && mail.list.messages.length}
  <div class="banner num" aria-live="polite">
    {t("messageList.bar.showingLoaded", { shown: mail.selection.visibleMessages.length, loaded: mail.list.messages.length })}
  </div>
{:else if mail.list.searchActive && !mail.list.listLoading && !mail.list.listError}
  <div class="banner num" role="status">
    {#if mail.list.searchQuery}
      {tp("messageList.bar.resultsFor", mail.list.messages.length, { query: mail.list.searchQuery })}
    {:else}
      {tp("messageList.bar.results", mail.list.messages.length)}
    {/if}
    {mail.list.messages.length >= (mail.list.unified ? MAX_SEARCH_RESULTS : 100) ? t("messageList.bar.newest", { max: mail.list.unified ? MAX_SEARCH_RESULTS : 100 }) : ""}
    {#if mail.list.unified && mail.list.allSearch?.filters.hasAttachments}
      · {t("messageList.bar.attachmentApprox")}
    {/if}
  </div>
{/if}

{#if mail.list.searchActive && !mail.list.listLoading && !mail.list.listError && mail.list.searchComplete === false}
  {@const shown = mail.list.messages.length}
  {@const matched = Math.max(shown, mail.list.searchMatches ?? shown)}
  <div class="banner notice num" role="status">
    {t("messageList.bar.newestOfMatches", { shown, matched })}
  </div>
{/if}

<style>
  .toolbar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0 var(--space-2) 0 var(--space-4);
    height: 48px;
    flex: none;
  }
  h1.title {
    flex: 0 1 auto;
    max-width: 40%;
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    font-family: var(--font-display);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    line-height: 1.2;
  }
  .spin-wrap {
    display: grid;
  }
  .spinning {
    animation: spin 0.9s linear infinite;
  }
  @media (prefers-reduced-motion: reduce) {
    .spinning {
      animation: sync-pulse 1.2s ease-in-out infinite;
    }
  }
  @keyframes sync-pulse {
    50% {
      opacity: 0.35;
    }
  }
  .searchbox {
    position: relative;
  }
  .suggest {
    position: absolute;
    top: calc(100% + 4px);
    /* Hangs from the field's right edge, so it stays inside the list column next to the reader. */
    right: 0;
    width: 300px;
    max-width: calc(100vw - 32px);
    z-index: 30;
    display: flex;
    flex-direction: column;
    max-height: 360px;
    overflow-y: auto;
    padding: var(--space-1) 0;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-raised, var(--surface-base));
  }
  .suggest h3 {
    margin: var(--space-2) 0 var(--space-1);
    font-size: var(--text-xs, var(--text-sm));
    font-weight: 600;
    color: var(--text-secondary);
  }
  .group-head { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); padding: 0 var(--space-3); }
  .all { padding: 0; border: 0; background: transparent; color: var(--text-link); font: inherit; font-size: var(--text-xs); cursor: pointer; }
  .all:hover { text-decoration: underline; }
  .hit { width: 100%; box-sizing: border-box; }
  .hit.person { flex-direction: row; align-items: center; gap: var(--space-3); }
  .hit .who { display: flex; flex-direction: column; min-width: 0; }
  .hit mark { background: var(--selection-active); color: inherit; border-radius: 2px; }
  .hit {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    min-width: 0;
    padding: 6px var(--space-3);
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .hit:hover:not(:disabled),
  .hit.active,
  .hit:focus-visible {
    background: var(--selection-rest);
  }
  .hit { transition: background var(--dur-fast) var(--ease); }
  .hit-name, .hit-sub {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hit-sub {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .searchbox {
    position: relative;
    flex: 1;
    min-width: 0;
  }
  .filters-btn {
    position: relative;
    flex: none;
  }
  .filters-btn.on {
    color: var(--selection-edge);
  }
  .fcount {
    position: absolute;
    top: 1px;
    right: 1px;
    min-width: 14px;
    padding: 0 3px;
    border-radius: var(--radius-pill);
    background: var(--action-primary);
    color: var(--action-primary-text);
    font-size: 10px;
    font-weight: 600;
    line-height: 14px;
    text-align: center;
  }
  .quick-pop {
    position: absolute;
    z-index: 5;
    top: calc(100% + 4px);
    right: 0;
    min-width: 180px;
    padding: var(--space-1);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-overlay);
    box-shadow: var(--overlay-shadow);
  }
  .pop-item {
    display: block;
    width: 100%;
    min-height: 32px;
    padding: 4px 10px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-primary);
    text-align: start;
  }
  .pop-item:hover {
    background: var(--action-quiet-hover);
  }
  .pop-item.on {
    background: var(--selection-open);
    font-weight: 600;
  }
  .search {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0 6px 0 10px;
    height: 32px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-base);
    color: var(--text-secondary);
    transition: border-color var(--dur-fast) var(--ease);
  }
  .search:focus-within {
    border-color: var(--border-focus);
    box-shadow: 0 0 0 1px var(--border-focus);
  }
  .search input {
    flex: 1;
    min-width: 0;
    height: 100%;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--text-primary);
  }
  .search input::-webkit-search-cancel-button {
    display: none;
  }
  .search input::placeholder {
    color: var(--text-placeholder);
  }
  .clear {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
  }
  .clear:hover {
    background: var(--action-quiet-hover);
    color: var(--text-primary);
  }
  .banner {
    padding: 2px var(--space-4) 6px;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    border-bottom: 1px solid var(--border-subtle);
  }
  .banner.warn {
    color: var(--status-danger);
    overflow-wrap: anywhere;
  }
  .banner.calm {
    color: var(--text-secondary);
    overflow-wrap: anywhere;
  }
  .banner.notice {
    padding: var(--space-2) var(--space-4);
    background: var(--status-warning-bg);
    color: var(--status-warning);
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    text-decoration: underline;
  }
</style>
