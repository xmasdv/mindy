<script lang="ts">
  import { tick, untrack } from "svelte";
  import { accountChipLabel } from "#lib/account-chip";
  import { moveGroups } from "#lib/move-targets";
  import { mail } from "#lib/store.svelte";
  import { tr, currentLocale } from "#lib/locale.svelte";
  import { isActionable, rowAccountId } from "#lib/mail/rows";
  import type { ListRow, SearchScope } from "#lib/types";
  import { listKeyAction } from "#lib/list-actions";
  import { dragBadgeText, dropTargetAt } from "#lib/drag-move";
  import { spamActions } from "#lib/spam";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import MessageListBar from "./MessageListBar.svelte";
  import MessageRow, { domId } from "./MessageRow.svelte";
  import { groupByDate } from "#lib/date-groups";
  import { view } from "#lib/view.svelte";
  import { flattenGroups, layoutOffsets, scrollTopToReveal, visibleRange, windowSections, OVERSCAN_ITEMS } from "#lib/virtual-list";
  import { ui } from "#lib/ui.svelte";
  import { seedFromMessage } from "#lib/rules";
  import { defaultOptions, hasCriteria, loadScope, saveScope, toFilters, type SearchOptions } from "#lib/search-all";

  let { searchInput = $bindable() }: { searchInput?: HTMLInputElement } = $props();

  let listEl = $state<HTMLDivElement>();
  let sentinel = $state<HTMLDivElement>();
  let query = $state("");
  let filtersOpen = $state(false);
  let options = $state<SearchOptions>({ ...defaultOptions(), scope: loadScope() });
  let suppressClick = false;

  // ---- Search across all accounts (when a unified view is open) ----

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

  function clear() {
    query = "";
    resetFilters();
    void mail.clearSearch();
    searchInput?.focus();
  }

  /** Where the open menu goes: the pointer's place, or (opened from the keyboard) the bottom of its row. */
  function menuPlace(menu: { at: { x: number; y: number } | null; rows: string[] }) {
    if (menu.at) return menu.at;
    const rect = rowElement(menu.rows[0])?.getBoundingClientRect();
    return { x: (rect?.left ?? 0) + 24, y: (rect?.bottom ?? 0) - 4 };
  }
  const rowElement = (id: string) => listEl?.querySelector(`[id="${domId(id)}"]`) ?? null;

  // ---- Pointer gestures: a press on a row, then a drag that moves the selection to a folder ----
  // The row keeps pointer capture during a drag, so the folder under the cursor comes from coordinates.
  let captured: { el: Element; id: number } | null = null;
  let badge = $state<{ x: number; y: number } | null>(null);

  function releaseCapture(pointerId?: number) {
    if (captured && (pointerId === undefined || captured.id === pointerId)) {
      try { captured.el.releasePointerCapture(captured.id); } catch { /* already released */ }
      captured = null;
    }
  }

  function press(event: PointerEvent, row: HTMLDivElement, id: string) {
    suppressClick = false;
    mail.beginPointerMove(id, event.pointerId, event.clientX, event.clientY);
    releaseCapture();
    try {
      row.setPointerCapture(event.pointerId);
      captured = { el: row, id: event.pointerId };
    } catch { /* capture is best-effort */ }
  }

  function choose(event: MouseEvent, id: string) {
    if (suppressClick) { suppressClick = false; return; }
    mail.clickRow(id, event.ctrlKey || event.metaKey, event.shiftKey);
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
    if (event.key === "Escape" && (mail.ui.dragRows.length || mail.ui.pointerArmed)) {
      event.preventDefault();
      event.stopPropagation();
      releaseCapture();
      badge = null;
      mail.cancelPointerMove();
    }
  }

  const folder = $derived(mail.currentFolder);
  const chipOf = (m: ListRow) => {
    if (!mail.list.unified) return null;
    const id = rowAccountId(m);
    const a = mail.accounts.find(id);
    return { id, label: a ? accountChipLabel(a, mail.accounts.items) : "", email: a ? a.email : "" };
  };
  const showRecipients = $derived(folder?.role === "sent" || folder?.role === "drafts");
  const compact = $derived(view.density === "compact");
  const groups = $derived(groupByDate(mail.selection.visibleMessages));
  const rowCount = $derived(mail.selection.visibleMessages.length);

  // ---- Virtualisation: only the rows near the viewport are in the DOM; spacers stand in for the rest ----
  // Heights are the rendered ones once measured (below); the rest take the mean of the measured ones of their kind.
  // Kept per density, since the compact row is shorter. Plain on purpose: layout reads them and measurements write them, so a reactive map would loop.
  const ROW_HEIGHT = { comfortable: 88, compact: 32 };
  const GROUP_HEIGHT = 28;
  const measured: Record<"comfortable" | "compact", Map<string, number>> = { comfortable: new Map(), compact: new Map() };
  let viewportHeight = $state(0);
  let scrollTop = $state(0);
  let measuredVersion = $state(0);
  let remeasure = $state(0);
  const items = $derived(flattenGroups(groups));
  const offsets = $derived.by(() => {
    void measuredVersion;
    return layoutOffsets(items, measured[view.density], { row: ROW_HEIGHT[view.density], group: GROUP_HEIGHT });
  });
  const range = $derived(visibleRange(offsets, scrollTop, viewportHeight, OVERSCAN_ITEMS));
  const windowed = $derived(windowSections(items, offsets, range.start, range.end));
  const activeRowId = $derived.by(() => {
    const id = mail.selection.cursorKey;
    return id !== null && windowed.sections.some((s) => s.rows.some((r) => r.row.id === id)) ? id : null;
  });
  // A row that is not rendered has no element to reveal: the list scrolls to its place first, then reveals it once it is rendered.
  let pendingReveal: string | null = null;

  // ---- Context menu: acts on the selection when the clicked row is in it, else on that row ----
  // The menu target lives in the store (refs, closed when its rows leave the list).

  function menuItems(rows: string[]): MenuItem[] {
    const messages = rows.map((r) => mail.list.find(r)).filter(isActionable);
    const one = rows.length === 1;
    const allSeen = messages.every((m) => m.seen);
    const allFlagged = messages.every((m) => m.flagged);
    const busy = mail.selection.batchBusy || mail.selection.specialBusy;
    // Folders of every account, grouped by account (a heading only when there are several).
    const groups = moveGroups(mail.accounts.items, mail.accounts.folders);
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

  // Keep the keyboard cursor row visible, even when it is outside the rendered rows. Only a cursor change reveals:
  // reading the scroll position here would pull the list back on every wheel tick.
  $effect(() => {
    const id = mail.selection.cursorKey;
    if (id === null) return;
    untrack(() => reveal(id));
  });

  function reveal(id: string) {
    const el = listEl;
    const index = items.findIndex((item) => item.kind === "row" && item.row.id === id);
    if (!el || index < 0) return;
    const rendered = rowElement(id);
    if (rendered) {
      rendered.scrollIntoView({ block: "nearest" });
      return;
    }
    const top = scrollTopToReveal(offsets, index, el.scrollTop, el.clientHeight);
    pendingReveal = id;
    if (top !== el.scrollTop) {
      el.scrollTop = top;
      scrollTop = el.scrollTop;
    }
  }

  // Measure what is on screen after each render. A height that differs moves every item below it (the spacers adjust).
  $effect(() => {
    void windowed;
    void remeasure;
    if (!listEl) return;
    const heights = measured[view.density];
    let changed = false;
    const record = (key: string, el: Element | null | undefined) => {
      const height = el?.getBoundingClientRect().height ?? 0;
      if (height > 0 && heights.get(key) !== height) {
        heights.set(key, height);
        changed = true;
      }
    };
    const heads = listEl.querySelectorAll<HTMLElement>(".group-head");
    windowed.sections.forEach((section, i) => {
      record(section.group.key, heads[i]);
      for (const item of section.rows) record(item.key, rowElement(item.row.id));
    });
    if (changed) untrack(() => measuredVersion++);
  });

  // A row that renders outside the viewport is revealed once it has its real height.
  $effect(() => {
    void windowed;
    void measuredVersion;
    if (pendingReveal === null) return;
    const el = rowElement(pendingReveal);
    if (!el) return;
    pendingReveal = null;
    el.scrollIntoView({ block: "nearest" });
  });

  // Row heights change with the width (a preview may wrap), so the rendered rows are measured again.
  $effect(() => {
    if (!listEl || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => remeasure++);
    observer.observe(listEl);
    return () => observer.disconnect();
  });

  /** Opens the menu of the cursor row; a row outside the rendered window is revealed first, so the menu can anchor to it. */
  async function openKeyboardMenu(id: string) {
    if (!rowElement(id)) {
      reveal(id);
      await tick();
    }
    mail.openMenu(null, id);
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
      void openKeyboardMenu(mail.selection.cursorKey);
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

<svelte:window onpointermove={pointerMove} onpointerup={pointerUp} onpointercancel={pointerCancel} onblur={() => { releaseCapture(); badge = null; mail.cancelPointerMove(); }} onkeydowncapture={onWindowKeydown} />

{#if badge && mail.ui.dragRows.length}
  <div class="drag-badge" style:left="{badge.x + 14}px" style:top="{badge.y + 14}px" aria-hidden="true">{dragBadgeText(mail.ui.dragRows.length, currentLocale() !== "en")}</div>
{/if}

<section class="pane" aria-label={tr("Messages", "Mensajes")}>
  <MessageListBar
    bind:searchInput
    bind:query
    bind:options
    bind:filtersOpen
    onsearch={runSearch}
    onreset={resetFilters}
    onscope={setScope}
    onclear={clear}
  />

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -- the grid is the one tab stop of the list; rows are reached with the arrow keys (aria-activedescendant) -->
  <div
    class="list"
    bind:this={listEl}
    bind:clientHeight={viewportHeight}
    role="grid"
    aria-label={tr("Message list", "Lista de mensajes")}
    aria-multiselectable="true"
    aria-rowcount={rowCount}
    tabindex="0"
    aria-activedescendant={activeRowId !== null ? domId(activeRowId) : undefined}
    aria-busy={mail.list.listLoading}
    onkeydown={onListKey}
    onscroll={(event) => { scrollTop = event.currentTarget.scrollTop; }}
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
      {#if windowed.leading > 0}<div class="spacer" style:height="{windowed.leading}px" aria-hidden="true"></div>{/if}
      {#each windowed.sections as section (section.group.key)}
      <div role="rowgroup" aria-label={section.group.label}>
        <div class="group-head" aria-hidden="true">{section.group.label}</div>
        {#if section.padBefore > 0}<div class="spacer" style:height="{section.padBefore}px" aria-hidden="true"></div>{/if}
        {#each section.rows as item (item.key)}
          {@const m = item.row}
          <MessageRow
            message={m}
            rowIndex={item.rowIndex}
            {compact}
            {showRecipients}
            selected={mail.selection.selected.has(m.id)}
            cursor={mail.selection.cursorKey === m.id}
            open={mail.reader.openKey === m.id || mail.selection.selected.has(m.id)}
            account={chipOf(m)}
            onpress={(event, row) => press(event, row, m.id)}
            onchoose={(event) => choose(event, m.id)}
            oncontext={(event) => mail.openMenu({ x: event.clientX, y: event.clientY }, m.id)}
            ontoggleflag={() => void mail.toggleFlagged([m.id])}
          />
        {/each}
        {#if section.padAfter > 0}<div class="spacer" style:height="{section.padAfter}px" aria-hidden="true"></div>{/if}
      </div>
      {/each}
      {#if windowed.trailing > 0}<div class="spacer" style:height="{windowed.trailing}px" aria-hidden="true"></div>{/if}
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
  <Menu x={place.x} y={place.y} items={menuItems(mail.ui.menu.rows)} label={tr("Message actions", "Acciones del mensaje")} emptyLabel={tr("No folders", "Sin carpetas")} onclose={() => mail.closeMenu()} />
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
  .list {
    flex: 1;
    overflow-y: auto;
    outline: none;
    padding: 0 0 var(--space-1);
    scroll-padding-top: 28px;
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
