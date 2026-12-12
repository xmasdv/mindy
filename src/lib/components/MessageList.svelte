<script lang="ts">
  import { accountChipLabel } from "#lib/account-chip";
  import { addressListLabel, senderLabel, folderLabel, formatFullDate, formatListDate } from "#lib/format";
  import { moveGroups } from "#lib/move-targets";
  import { mail } from "#lib/store.svelte";
  import { tr, currentLocale } from "#lib/locale.svelte";
  import { userMessage } from "#lib/errors";
  import { isActionable, rowAccountId } from "#lib/mail/rows";
  import type { ListRow } from "#lib/types";
  import { listKeyAction, QUICK_FILTERS, type QuickFilter } from "#lib/list-actions";
  import { dragBadgeText, dropTargetAt } from "#lib/drag-move";
  import { spamActions } from "#lib/spam";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import QuickFilters from "./QuickFilters.svelte";
  import SelectionToolbar from "./SelectionToolbar.svelte";
  import { accountColor, avatarColor, initials } from "#lib/avatar";
  import SenderAvatar from "./SenderAvatar.svelte";
  import { groupByDate } from "#lib/date-groups";
  import { view } from "#lib/view.svelte";
  import { ui } from "#lib/ui.svelte";
  import { seedFromMessage } from "#lib/rules";
  import { activeFilterCount, defaultOptions, hasCriteria, loadScope, MAX_SEARCH_RESULTS, saveScope, toFilters } from "#lib/search-all";
  import type { SearchScope } from "#lib/types";
  import SearchFilters from "./SearchFilters.svelte";

  let { searchInput = $bindable() }: { searchInput?: HTMLInputElement } = $props();

  let listEl = $state<HTMLDivElement>();
  let sentinel = $state<HTMLDivElement>();
  let query = $state("");
  let suppressClick = false;

  // ---- Search across all accounts (when a unified view is open) ----
  let options = $state({ ...defaultOptions(), scope: loadScope() });
  let filtersOpen = $state(false);
  let searchBox = $state<HTMLDivElement>();
  const filterCount = $derived(mail.list.unified ? activeFilterCount(options) : mail.selection.quickFilter === "all" ? 0 : 1);
  const quickLabel = (f: QuickFilter) =>
    f === "all" ? tr("All", "Todos") : f === "unread" ? tr("Unread", "No leídos") : f === "flagged" ? tr("Flagged", "Destacados") : tr("With attachments", "Con adjuntos");

  function runSearch() {
    if (!mail.list.unified) return void mail.search(query);
    const filters = toFilters(options);
    if (!hasCriteria(query, filters)) {
      // Nothing to search for: leave the search results if they are open.
      if (mail.list.searchActive) void mail.clearSearch();
      return;
    }
    filtersOpen = false;
    void mail.searchAll(query, filters, options.scope);
  }

  function setScope(scope: SearchScope) {
    options.scope = scope;
    saveScope(scope);
  }

  function resetFilters() {
    options = { ...defaultOptions(), scope: options.scope };
  }

  function onWindowPointerDown(event: PointerEvent) {
    if (filtersOpen && !searchBox?.contains(event.target as Node)) filtersOpen = false;
  }

  /** A row id as a DOM id (a ref key holds quotes and spaces; an IDREF cannot). */
  const domId = (id: string) => `msg-${encodeURIComponent(id)}`;
  const rowElement = (id: string) => listEl?.querySelector(`[id="${domId(id)}"]`) ?? null;

  /** Where the open menu goes: the pointer's place, or (opened from the keyboard) the bottom of its row. */
  function menuPlace(menu: { at: { x: number; y: number } | null; rows: string[] }) {
    if (menu.at) return menu.at;
    const rect = rowElement(menu.rows[0])?.getBoundingClientRect();
    return { x: (rect?.left ?? 0) + 24, y: (rect?.bottom ?? 0) - 4 };
  }

  // The row keeps pointer capture during a drag, so the folder under the cursor comes from coordinates.
  let captured: { el: Element; id: number } | null = null;
  let badge = $state<{ x: number; y: number } | null>(null);

  function releaseCapture(pointerId?: number) {
    if (captured && (pointerId === undefined || captured.id === pointerId)) {
      try { captured.el.releasePointerCapture(captured.id); } catch { /* already released */ }
      captured = null;
    }
  }

  function pointerMove(event: PointerEvent) {
    if (mail.updatePointerMove(event.pointerId, event.clientX, event.clientY)) {
      suppressClick = true;
      badge = { x: event.clientX, y: event.clientY };
      mail.updateDragHover(dropTargetAt(event.clientX, event.clientY));
    }
  }

  function pointerUp(event: PointerEvent) {
    releaseCapture(event.pointerId);
    badge = null;
    void mail.endPointerMove(event.pointerId, dropTargetAt(event.clientX, event.clientY));
  }

  function pointerCancel(event: PointerEvent) {
    releaseCapture(event.pointerId);
    badge = null;
    mail.cancelPointerMove(event.pointerId);
  }

  function onWindowKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && (mail.ui.dragRows.length || mail.pointerArmed)) {
      event.preventDefault();
      event.stopPropagation();
      releaseCapture();
      badge = null;
      mail.cancelPointerMove();
    }
  }

  const folder = $derived(mail.currentFolder);
  const accountLabel = (id: string | undefined) => {
    const a = mail.accounts.find((x) => x.id === id);
    return a ? a.email : "";
  };
  const chipLabel = (id: string) => {
    const a = mail.accounts.find((x) => x.id === id);
    return a ? accountChipLabel(a, mail.accounts) : "";
  };
  const showRecipients = $derived(folder?.role === "sent" || folder?.role === "drafts");
  const compact = $derived(view.density === "compact");
  const groups = $derived(groupByDate(mail.selection.visibleMessages));
  const filtered = $derived(mail.selection.quickFilter !== "all");

  // ---- Context menu: acts on the selection when the clicked row is in it, else on that row ----
  // The menu target lives in the store (refs, closed when its rows leave the list).

  function menuItems(rows: string[]): MenuItem[] {
    const messages = rows.map((r) => mail.list.find(r)).filter(isActionable);
    const one = rows.length === 1;
    const allSeen = messages.every((m) => m.seen);
    const allFlagged = messages.every((m) => m.flagged);
    const busy = mail.selection.batchBusy || mail.selection.specialBusy;
    // Folders of every account, grouped by account (a heading only when there are several).
    const groups = moveGroups(mail.accounts, mail.folders);
    const targets: MenuItem[] = groups.flatMap((g): MenuItem[] => [
      ...(groups.length > 1 ? [{ label: g.account, heading: true, disabled: true }] : []),
      ...g.targets.map((t) => ({ label: t.label, icon: t.icon, run: () => void mail.moveSelected(t.accountId, t.path, rows) })),
    ]);
    const [row] = rows;
    const spam = spamActions(rows.map((r) => mail.roleOfRow(r)));
    // The seed's account is the row's own (the open folder is null in unified views).
    const ruleSeed = one && messages[0] ? seedFromMessage(messages[0], messages[0].ref.accountId) : null;
    return [
      { label: tr("Reply", "Responder"), icon: "reply", disabled: !one, run: () => void mail.composeFor(row, "reply") },
      { label: tr("Reply all", "Responder a todos"), icon: "reply", disabled: !one, run: () => void mail.composeFor(row, "replyAll") },
      { label: tr("Forward", "Reenviar"), icon: "forward", disabled: !one, run: () => void mail.composeFor(row, "forward") },
      allSeen
        ? { label: tr("Mark as unread", "Marcar como no leído"), icon: "mail", separator: true, disabled: busy, run: () => void mail.setSeen(rows, false) }
        : { label: tr("Mark as read", "Marcar como leído"), icon: "check", separator: true, disabled: busy, run: () => void mail.setSeen(rows, true) },
      { label: allFlagged ? tr("Remove flag", "Quitar destacado") : tr("Flag", "Destacar"), icon: "star", run: () => void mail.setFlagged(rows, !allFlagged) },
      { label: tr("Archive", "Archivar"), icon: "archive", separator: true, disabled: busy, run: () => void mail.moveToSpecial("archive", rows) },
      ...(spam.spam ? [{ label: tr("Report spam", "Es spam"), icon: "junk", disabled: busy, run: () => void mail.reportSpam(true, rows) }] : []),
      ...(spam.notSpam ? [{ label: tr("Not spam", "No es spam"), icon: "junk", disabled: busy, run: () => void mail.reportSpam(false, rows) }] : []),
      {
        label: tr("Move to…", "Mover a…"),
        icon: "move",
        disabled: busy,
        submenu: targets,
        emptyLabel: tr("No folders", "Sin carpetas"),
      },
      { label: tr("Create rule…", "Crear regla…"), icon: "settings", disabled: !ruleSeed, run: () => { if (ruleSeed) ui.ruleSeed = ruleSeed; } },
      { label: tr("Delete", "Eliminar"), icon: "trash", danger: true, separator: true, run: () => void mail.requestDelete(rows) },
    ];
  }

  // Keep the search box in sync when the store clears the query (folder change).
  $effect(() => {
    if (!mail.list.searchActive && !mail.list.searchQuery) query = "";
  });

  // Infinite scroll: load the next page when the sentinel scrolls into view.
  $effect(() => {
    if (!sentinel || !listEl) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) void mail.loadMore();
      },
      { root: listEl, rootMargin: "400px 0px" },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  });

  // Keep the keyboard cursor row visible.
  $effect(() => {
    const id = mail.selection.cursorKey;
    if (id === null || !listEl) return;
    rowElement(id)?.scrollIntoView({ block: "nearest" });
  });

  function sender(m: ListRow) {
    if (showRecipients) return m.to.length ? tr(`To: ${addressListLabel(m.to)}`, `Para: ${addressListLabel(m.to)}`) : tr("(no recipients)", "(sin destinatarios)");
    return senderLabel(m.from) || tr("(No sender)", "(Sin remitente)");
  }

  /** The person the avatar stands for: recipient in Sent/Drafts, sender elsewhere. */
  function avatarPerson(m: ListRow) {
    return showRecipients ? m.to[0] : m.from[0];
  }

  function onSearchKey(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      runSearch();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (query || mail.list.searchActive) clear();
      else (event.currentTarget as HTMLInputElement).blur();
    }
  }

  function clear() {
    query = "";
    resetFilters();
    void mail.clearSearch();
    searchInput?.focus();
  }

  function onListKey(event: KeyboardEvent) {
    const typing = !!(event.target as HTMLElement | null)?.closest?.("input, textarea, select, [contenteditable]");
    const action = listKeyAction(event, typing, mail.selection.selected.size);
    if (action) {
      event.preventDefault();
      if (action === "selectAll") mail.selectAllVisible();
      else mail.clearSelection();
      return;
    }
    if (!typing && (event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey)) && mail.selection.cursorKey !== null) {
      event.preventDefault();
      mail.openMenu(null, mail.selection.cursorKey);
      return;
    }
    // Arrow keys/Enter when the list itself has focus (global j/k are handled by the page).
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const delta = event.key === "ArrowDown" ? 1 : -1;
      // Shift extends the selection from its anchor, as Shift+click does.
      if (event.shiftKey && !typing) mail.extendSelection(delta);
      else mail.moveCursor(delta);
    } else if (event.key === "Enter" && mail.selection.cursorKey !== null) {
      event.preventDefault();
      void mail.open(mail.selection.cursorKey);
    }
  }
</script>

<svelte:window onpointerdown={onWindowPointerDown} onpointermove={pointerMove} onpointerup={pointerUp} onpointercancel={pointerCancel} onblur={() => { releaseCapture(); badge = null; mail.cancelPointerMove(); }} onkeydowncapture={onWindowKeydown} />

{#if badge && mail.ui.dragRows.length}
  <div class="drag-badge" style:left="{badge.x + 14}px" style:top="{badge.y + 14}px" aria-hidden="true">{dragBadgeText(mail.ui.dragRows.length, currentLocale() !== "en")}</div>
{/if}

<section class="pane" aria-label={tr("Messages", "Mensajes")}>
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
            <button class="clear" type="button" aria-label={tr("Clear search", "Borrar búsqueda")} onclick={clear}><Icon name="x" size={14} /></button>
          {:else}
            <kbd aria-hidden="true">/</kbd>
          {/if}
        </div>
        {#if mail.list.unified && filtersOpen}
          <SearchFilters bind:options onsearch={runSearch} onreset={resetFilters} onscope={setScope} onclose={() => (filtersOpen = false)} />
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

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -- the grid is the one tab stop of the list; rows are reached with the arrow keys (aria-activedescendant) -->
  <div
    class="list"
    bind:this={listEl}
    role="grid"
    aria-label={tr("Message list", "Lista de mensajes")}
    aria-multiselectable="true"
    tabindex="0"
    aria-activedescendant={mail.selection.cursorKey !== null ? domId(mail.selection.cursorKey) : undefined}
    aria-busy={mail.list.listLoading}
    onkeydown={onListKey}
  >
    {#if mail.list.listLoading && !mail.list.messages.length}
      {#each Array.from({ length: 9 }, (_, i) => i) as i (i)}
        <div class="skel-row" aria-hidden="true">
          <div class="skel-line"><span class="skeleton" style:width="{38 + ((i * 17) % 30)}%"></span><span class="skeleton" style:width="44px"></span></div>
          <span class="skeleton" style:width="{55 + ((i * 23) % 35)}%"></span>
        </div>
      {/each}
    {:else if mail.list.listError}
      <div class="state error" role="alert">
        <Icon name="alert" size={22} />
        <p class="state-title">{tr("Couldn’t load messages", "No se pudieron cargar los mensajes")}</p>
        <p class="state-detail">{mail.list.listError}</p>
        <button class="btn" type="button" onclick={() => mail.refresh()}>{tr("Try again", "Intentar de nuevo")}</button>
      </div>
    {:else if !mail.list.current && !mail.list.unified}
      <div class="state"><p class="state-detail">{tr("Select a folder.", "Selecciona una carpeta.")}</p></div>
    {:else if !mail.list.messages.length}
      <div class="state">
        <Icon name={mail.list.searchActive ? "search" : "inbox"} size={22} />
        <p class="state-title">{mail.list.searchActive ? tr("No matches", "Sin resultados") : tr("This folder is empty", "Esta carpeta está vacía")}</p>
        {#if mail.list.searchActive}
          <button class="btn" type="button" onclick={clear}>{tr("Clear search", "Borrar búsqueda")}</button>
        {/if}
      </div>
    {:else if !mail.selection.visibleMessages.length}
      <div class="state">
        <Icon name="search" size={22} />
        <p class="state-title">{tr("No loaded messages match this filter", "Ningún mensaje cargado coincide con este filtro")}</p>
        {#if mail.list.hasMore}
          <button class="btn" type="button" disabled={mail.list.loadingMore} onclick={() => mail.loadMore()}>{tr("Load more", "Cargar más")}</button>
        {/if}
        <button class="btn quiet" type="button" onclick={() => mail.setQuickFilter("all")}>{tr("Show all", "Mostrar todos")}</button>
      </div>
    {:else}
      {#each groups as group (group.key)}
      <div role="rowgroup" aria-label={group.label}>
        <div class="group-head" aria-hidden="true">{group.label}</div>
      {#each group.items as m (m.id)}
        {@const row = m.id}
        {@const person = avatarPerson(m)}
        {@const chosen = mail.selection.selected.has(row)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -- keyboard is handled by the grid (aria-activedescendant); the row only adds pointer gestures -->
        <div
          id={domId(row)}
          role="row"
          tabindex="-1"
          aria-selected={chosen}
          class={["row", compact && "compact", !m.seen && "unread", mail.selection.cursorKey === row && "cursor", (mail.reader.openKey === row || chosen) && "open"]}
          onpointerdown={(event) => {
            if (event.button !== 0 || !event.isPrimary || (event.target as Element).closest("button, input")) return;
            suppressClick = false;
            mail.beginPointerMove(row, event.pointerId, event.clientX, event.clientY);
            releaseCapture();
            try {
              event.currentTarget.setPointerCapture(event.pointerId);
              captured = { el: event.currentTarget, id: event.pointerId };
            } catch { /* capture is best-effort */ }
          }}
          ondragstart={(event) => event.preventDefault()}
          oncontextmenu={(event) => {
            event.preventDefault();
            mail.openMenu({ x: event.clientX, y: event.clientY }, row);
          }}
          onclick={(event) => {
            // The star is a button in its own cell of this row: its click is the star's, not the row's.
            if ((event.target as Element).closest("button")) return;
            if (suppressClick) { suppressClick = false; return; }
            mail.clickRow(row, event.ctrlKey || event.metaKey, event.shiftKey);
          }}
        >
          <div role="gridcell" class="cell main">
          <span class="dot" aria-hidden="true"></span>
          {#if !compact}
            <SenderAvatar email={showRecipients ? "" : (person?.email ?? "")} verified={m.senderVerified} label={initials(person)} background={avatarColor(person?.email ?? "")} />
          {/if}
          <div class="content">
          <div class="line1">
            <span class="from">{sender(m)}</span>
            {#if m.answered}<span class="answered" title={tr("Replied", "Respondido")}><Icon name="reply" size={12} label={tr("Replied", "Respondido")} /></span>{/if}
            {#if mail.list.unified}{@const account = rowAccountId(m)}<span class="acct" title={accountLabel(account)} style:--chip={accountColor(account)}><span class="acct-text" aria-hidden="true">{chipLabel(account)}</span><span class="sr-only">{accountLabel(account)}</span></span>{/if}
            <time class="date num" datetime={m.date ?? undefined} title={formatFullDate(m.date)}>{formatListDate(m.date)}</time>
          </div>
          <div class="line2">
            <span class="subject">{m.subject || tr("(no subject)", "(sin asunto)")}</span>
          </div>
          {#if !compact && m.preview}<div class="preview">{m.preview}</div>{/if}
          </div>
          {#if !m.seen}<span class="sr-only">{tr("Unread", "No leído")}</span>{/if}
          </div>
          <!-- The star is its own cell: a button never sits inside the cell that selects the row. -->
          <div role="gridcell" class="cell flag">
            <button
              type="button"
              tabindex="-1"
              class={["star", m.flagged && "on"]}
              aria-label={m.flagged ? tr("Unflag", "Quitar destacado") : tr("Flag", "Destacar")}
              aria-pressed={m.flagged}
              onclick={() => void mail.toggleFlagged([row])}
            >
              <Icon name="star" size={14} filled={m.flagged} />
            </button>
          </div>
        </div>
      {/each}
      </div>
      {/each}
      <div bind:this={sentinel} class="sentinel"></div>
      {#if mail.list.hasMore}
        <div class="more">
          <button class="btn quiet" type="button" disabled={mail.list.loadingMore} onclick={() => mail.loadMore()}>
            {#if mail.list.loadingMore}<span class="spinner"></span> {tr("Loading…", "Cargando…")}{:else}{tr("Load more", "Cargar más")}{/if}
          </button>
        </div>
      {/if}
    {/if}
  </div>
</section>

{#if mail.ui.menu}
  {@const place = menuPlace(mail.ui.menu)}
  <Menu x={place.x} y={place.y} items={menuItems(mail.ui.menu.rows)} label={tr("Message actions", "Acciones del mensaje")} onclose={() => mail.closeMenu()} />
{/if}

<style>
  .pane {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    background: var(--pane-list-bg);
    border-radius: var(--radius-pane);
    box-shadow: var(--pane-shadow);
    overflow: hidden;
  }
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
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    text-decoration: underline;
  }
  .acct {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 96px;
    display: inline-flex;
    align-items: center;
    padding: 0 7px;
    height: 16px;
    border-radius: 999px;
    font-size: var(--text-xs);
    font-weight: 600;
    line-height: 16px;
    /* Translucent tint works on any row background (hover, selected); text mixes toward the primary text color for AA in light and dark. */
    background: color-mix(in srgb, var(--chip) 18%, transparent);
    color: color-mix(in srgb, var(--chip) 30%, var(--text-primary));
    border: 1px solid color-mix(in srgb, var(--chip) 35%, transparent);
  }
  .acct-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row.open .acct {
    box-shadow: var(--selection-strong-chip-ring);
  }
  .group-head {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 6px var(--space-4) 4px;
    background: var(--pane-list-bg);
    border-bottom: 1px solid var(--border-subtle);
    font-size: var(--text-xs);
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-secondary);
  }
  .content {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .preview {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    font-size: var(--text-preview);
    color: var(--row-muted, var(--text-secondary));
  }
  /* Compact: one line, no avatar or preview. */
  .row.compact {
    padding-block: 5px;
  }
  .row.compact .content {
    flex-direction: row;
    align-items: center;
    gap: var(--space-2);
  }
  .row.compact .line1,
  .row.compact .line2 {
    display: contents;
  }
  .row.compact .from {
    flex: 0 0 32%;
  }
  .row.compact .date {
    order: 5;
  }
  .row.compact .date {
    margin-inline-end: 22px;
  }
  .list {
    flex: 1;
    overflow-y: auto;
    outline: none;
    padding: 0 0 var(--space-1);
    scroll-padding-top: 28px;
  }
  .list:focus-visible .row.cursor {
    box-shadow: inset 0 0 0 2px var(--border-focus);
  }
  .row {
    position: relative;
    display: flex;
    flex-direction: row;
    align-items: flex-start;
    gap: 10px;
    margin: 0 var(--space-2);
    padding: 8px 10px 8px 22px;
    font-size: var(--text-body);
    border-radius: var(--radius-row);
    border-bottom: var(--row-separator);
    cursor: default;
    user-select: none;
    -webkit-user-select: none;
    -webkit-user-drag: none;
    touch-action: none;
    transition: background-color var(--dur-fast) var(--ease);
  }
  .row :global(*) {
    -webkit-user-drag: none;
    user-select: none;
  }
  .drag-badge {
    position: fixed;
    z-index: 1000;
    pointer-events: none;
    padding: 4px 10px;
    border-radius: var(--radius-md);
    background: var(--action-primary);
    color: var(--action-primary-text);
    font-size: var(--text-body);
    box-shadow: var(--overlay-shadow);
    white-space: nowrap;
  }
  .row:hover {
    background: var(--selection-hover);
    border-bottom-color: transparent;
  }
  .row.cursor {
    background: var(--selection-hover);
    box-shadow: inset 0 0 0 1px var(--border-default);
  }
  .row.open {
    background: var(--selection-strong-bg);
    box-shadow: none;
    border-bottom-color: transparent;
    /* Text roles on a selected row; defaults equal the normal row colors (Brisa overrides the tokens). */
    --row-text: var(--selection-strong-text);
    --row-muted: var(--selection-strong-muted);
    --row-dot: var(--selection-strong-dot);
    --row-flag: var(--selection-strong-flag);
  }
  .row.open:hover {
    background: var(--selection-strong-bg-hover);
  }
  .row.open::before {
    content: "";
    position: absolute;
    inset-inline-start: 0;
    top: 8px;
    bottom: 8px;
    width: 2px;
    border-radius: 2px;
    background: var(--selection-strong-edge);
  }
  .dot {
    position: absolute;
    inset-inline-start: 7px;
    top: 21px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: transparent;
  }
  .row.compact .dot {
    top: 50%;
    transform: translateY(-50%);
  }
  .row.compact { align-items: center; }
  .unread .dot {
    background: var(--row-dot, var(--data-unread));
  }
  .line1,
  .line2 {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  .from {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--row-text, var(--text-primary));
  }
  .answered {
    color: var(--row-muted, var(--text-secondary));
    display: grid;
  }
  .date {
    flex: none;
    font-size: var(--text-sm);
    color: var(--row-muted, var(--text-secondary));
  }
  .subject {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--row-muted, var(--text-secondary));
  }
  /* Unread uses weight without changing row geometry. */
  .unread .from,
  .unread .subject {
    font-weight: 600;
    color: var(--row-text, var(--text-primary));
  }
  .cell.main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: row;
    align-items: inherit;
    gap: 10px;
  }
  /* The star cell sits over the right end of the second line (or the middle of a compact row). */
  .cell.flag {
    position: absolute;
    inset-inline-end: 10px;
    top: 31px;
  }
  .row.compact .cell.flag {
    top: 50%;
    transform: translateY(-50%);
  }
  .line2 {
    padding-inline-end: 22px;
  }
  .star {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    margin: 0;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--row-muted, var(--text-secondary));
    opacity: 0;
    transition:
      opacity var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
  }
  .row:hover .star,
  .row.cursor .star,
  .row.open .star,
  .star.on {
    opacity: 1;
  }
  .star:hover {
    color: var(--row-flag, var(--data-flagged));
  }
  .star.on {
    color: var(--row-flag, var(--data-flagged));
  }
  .skel-row {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 0 var(--space-2);
    padding: 11px 10px 11px 22px;
  }
  .skel-line {
    display: flex;
    justify-content: space-between;
    gap: var(--space-4);
  }
  .skel-row .skeleton {
    display: block;
    height: 10px;
  }
  .state {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-8) var(--space-6);
    text-align: center;
    color: var(--text-secondary);
  }
  .state p {
    margin: 0;
  }
  .state-title {
    font-weight: 600;
    color: var(--text-primary);
  }
  .state-detail {
    font-size: var(--text-sm);
    overflow-wrap: anywhere;
  }
  .state.error :global(svg) {
    color: var(--status-danger);
  }
  .state .btn {
    margin-top: var(--space-2);
  }
  .sentinel {
    height: 1px;
  }
  .more {
    display: flex;
    justify-content: center;
    padding: var(--space-2) 0 var(--space-3);
  }
</style>
