<script lang="ts">
  import { api } from "#lib/api";
  import { folderLabel } from "#lib/format";
  import { t, tp } from "#lib/i18n";
  import { userMessage } from "#lib/errors";
  import { QUICK_FILTERS, type QuickFilter } from "#lib/list-actions";
  import { setLastCategory } from "#lib/settings-nav";
  import { mail } from "#lib/store.svelte";
  import { activeFilterCount, MAX_SEARCH_RESULTS, type SearchOptions } from "#lib/search-all";
  import type { SearchScope } from "#lib/types";
  import { ui } from "#lib/ui.svelte";
  import Icon from "./Icon.svelte";
  import QuickFilters from "./QuickFilters.svelte";
  import SearchFilters from "./SearchFilters.svelte";
  import SelectionToolbar from "./SelectionToolbar.svelte";

  interface Props {
    searchInput?: HTMLInputElement;
    query: string;
    options: SearchOptions;
    filtersOpen: boolean;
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
    onsearch,
    onreset,
    onscope,
    onclear,
  }: Props = $props();

  let searchBox = $state<HTMLDivElement>();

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
  const retryMinutes = $derived(
    primaryFailure && primaryFailure.kind !== "auth" && primaryFailure.retryAfter && primaryFailure.retryAfter > 0
      ? Math.max(1, Math.ceil(primaryFailure.retryAfter / 60))
      : null,
  );

  async function retryBar() {
    if (mail.list.unified) {
      const ids = [...new Set(mail.list.unifiedFailures.map((f) => f.accountId))];
      await Promise.allSettled(ids.map((id) => api.retryAccount(id)));
    } else if (mail.list.current) {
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

  function onSearchKey(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      onsearch();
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
        />
        {#if query || mail.list.searchActive}
          <button class="clear" type="button" aria-label={t("messageList.clearSearch")} onclick={onclear}><Icon name="x" size={14} /></button>
        {:else}
          <kbd aria-hidden="true">/</kbd>
        {/if}
      </div>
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

{#if mail.list.unified && primaryFailure}
  <div class="banner warn" role="alert">
    {t("messageList.bar.unifiedFailed")} {mail.list.unifiedFailures
      .map((f) => accountLabel(f.accountId) || f.accountId)
      .join(", ")}: {#if primaryFailure.kind === "auth"}{t("messageList.bar.checkPassword")}
      <button class="link" type="button" onclick={editAccounts}>{t("common.edit")}</button>
    {:else}{userMessage(primaryFailure)}{#if retryMinutes !== null} · {t("messageList.bar.nextAttemptIn", { minutes: retryMinutes })}{/if}
      <button class="link" type="button" onclick={() => void retryBar()}>{t("messageList.bar.retry")}</button>
    {/if}
  </div>
{/if}

{#if mail.list.syncError}
  <div class="banner" role="alert">
    {t("messageList.bar.syncFailed")} {mail.list.syncError}
    <button class="link" type="button" onclick={() => void retryBar()}>{t("messageList.bar.retry")}</button>
  </div>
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
