<script lang="ts">
  import { folderLabel } from "#lib/format";
  import { tr } from "#lib/locale.svelte";
  import { userMessage } from "#lib/errors";
  import { QUICK_FILTERS, type QuickFilter } from "#lib/list-actions";
  import { mail } from "#lib/store.svelte";
  import { activeFilterCount, MAX_SEARCH_RESULTS, type SearchOptions } from "#lib/search-all";
  import type { SearchScope } from "#lib/types";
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
    f === "all" ? tr("All", "Todos") : f === "unread" ? tr("Unread", "No leídos") : f === "flagged" ? tr("Flagged", "Destacados") : tr("With attachments", "Con adjuntos");
  const accountLabel = (id: string | undefined) => {
    const a = mail.accounts.find(id);
    return a ? a.email : "";
  };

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
    <h1 class="title" data-tauri-drag-region title={mail.list.unified ? undefined : mail.currentAccount?.email}>{mail.list.unified ? mail.unifiedTitle : folder ? folderLabel(folder) : tr("Mail", "Correo")}</h1>
    <div class="searchbox" bind:this={searchBox}>
      <div class="search">
        <Icon name="search" size={15} />
        <input
          bind:this={searchInput}
          bind:value={query}
          type="search"
          placeholder={mail.list.unified ? tr("Search all", "Buscar en todo") : tr("Search", "Buscar")}
          aria-label={mail.list.unified ? tr("Search all accounts (press Enter)", "Buscar en todas las cuentas (presiona Enter)") : tr("Search this folder (press Enter)", "Buscar en esta carpeta (presiona Enter)")}
          spellcheck="false"
          disabled={!mail.list.current && !mail.list.unified}
          onkeydown={onSearchKey}
        />
        {#if query || mail.list.searchActive}
          <button class="clear" type="button" aria-label={tr("Clear search", "Borrar búsqueda")} onclick={onclear}><Icon name="x" size={14} /></button>
        {:else}
          <kbd aria-hidden="true">/</kbd>
        {/if}
      </div>
      {#if mail.list.unified && filtersOpen}
        <SearchFilters bind:options onsearch={onsearch} onreset={onreset} onscope={onscope} onclose={() => (filtersOpen = false)} />
      {:else if !mail.list.unified && filtersOpen}
        <div id="search-filters" class="quick-pop" role="dialog" aria-label={tr("Filter messages", "Filtrar mensajes")}>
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
      title={tr("Filters", "Filtros")}
      aria-label={filterCount ? tr(`Filters (${filterCount})`, `Filtros (${filterCount})`) : tr("Filters", "Filtros")}
      onclick={() => (filtersOpen = !filtersOpen)}
    >
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 5h16l-6 8v6l-4-2v-4z" /></svg>{#if filterCount}<span class="fcount num">{filterCount}</span>{/if}
    </button>
    <button
      class="icon-btn"
      type="button"
      aria-label={mail.list.listLoading ? tr("Syncing…", "Sincronizando…") : tr("Refresh", "Actualizar")}
      title={mail.list.listLoading ? tr("Syncing…", "Sincronizando…") : tr("Refresh", "Actualizar")}
      aria-busy={mail.list.listLoading ? "true" : "false"}
      disabled={!mail.list.current && !mail.list.unified}
      onclick={() => { if (!mail.list.listLoading) mail.refresh(); }}
    >
      <span class={["spin-wrap", mail.list.listLoading && "spinning"]}><Icon name="refresh" /></span>
    </button>
  </header>
{/if}

<QuickFilters />

{#if mail.list.unified && mail.list.unifiedFailures.length}
  <div class="banner warn" role="alert">
    {tr("Couldn’t reach", "No se pudo conectar con")} {mail.list.unifiedFailures
      .map((f) => accountLabel(f.accountId) || f.accountId)
      .join(", ")}: {userMessage(mail.list.unifiedFailures[0])}
    <button class="link" type="button" onclick={() => mail.refresh()}>{tr("Retry", "Reintentar")}</button>
  </div>
{/if}

{#if mail.list.syncError}
  <div class="banner" role="alert">
    {tr("Could not sync with the server; showing saved headers, read-only.", "No se pudo sincronizar con el servidor; se muestran cabeceras guardadas, solo lectura.")} {mail.list.syncError}
    <button class="link" type="button" onclick={() => mail.refresh()}>{tr("Retry", "Reintentar")}</button>
  </div>
{/if}

{#if filtered && !mail.list.listLoading && !mail.list.listError && mail.list.messages.length}
  <div class="banner num" aria-live="polite">
    {tr(`Showing ${mail.selection.visibleMessages.length} of ${mail.list.messages.length} loaded · the filter only applies to loaded messages`, `Mostrando ${mail.selection.visibleMessages.length} de ${mail.list.messages.length} cargados · el filtro solo aplica a los mensajes cargados`)}
  </div>
{:else if mail.list.searchActive && !mail.list.listLoading && !mail.list.listError}
  <div class="banner num" role="status">
    {#if mail.list.searchQuery}
      {tr(`${mail.list.messages.length} ${mail.list.messages.length === 1 ? "result" : "results"} for “${mail.list.searchQuery}”`, `${mail.list.messages.length} ${mail.list.messages.length === 1 ? "resultado" : "resultados"} para “${mail.list.searchQuery}”`)}
    {:else}
      {tr(`${mail.list.messages.length} ${mail.list.messages.length === 1 ? "result" : "results"}`, `${mail.list.messages.length} ${mail.list.messages.length === 1 ? "resultado" : "resultados"}`)}
    {/if}
    {mail.list.messages.length >= (mail.list.unified ? MAX_SEARCH_RESULTS : 100) ? tr(` (newest ${mail.list.unified ? MAX_SEARCH_RESULTS : 100})`, ` (los ${mail.list.unified ? MAX_SEARCH_RESULTS : 100} más recientes)`) : ""}
    {#if mail.list.unified && mail.list.allSearch?.filters.hasAttachments}
      · {tr("attachment filter is approximate", "el filtro de adjuntos es aproximado")}
    {/if}
  </div>
{/if}

{#if mail.list.searchActive && !mail.list.listLoading && !mail.list.listError && mail.list.searchComplete === false}
  {@const shown = mail.list.messages.length}
  {@const matched = Math.max(shown, mail.list.searchMatches ?? shown)}
  <div class="banner notice num" role="status">
    {tr(
      `Showing the newest ${shown} of at least ${matched} matches. Narrow the search to see older ones.`,
      `Se muestran los ${shown} más recientes de al menos ${matched} resultados. Acota la búsqueda para ver los anteriores.`,
    )}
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
