<script lang="ts">
  // The cursor ring is a keyboard aid: it shows while the list is driven with the arrow keys (or
  // focused with Tab) and goes away as soon as the pointer is used. `:focus-visible` alone is not
  // enough: once any key was pressed the browser keeps it on, so a later mouse click kept the ring.
  import { untrack } from "svelte";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { SvelteMap } from "svelte/reactivity";
  import { accountChipLabel } from "#lib/account-chip";
  import { api } from "#lib/api";
  import { moveGroups } from "#lib/move-targets";
  import { mail } from "#lib/store.svelte";
  import { theme } from "#lib/theme.svelte";
  import { errorDetail, userMessage } from "#lib/errors";
  import { showsSignInAgain } from "#lib/accounts-settings";
  import { t } from "#lib/i18n";
  import { isActionable, rowAccountId, rowFolderName, rowRef } from "#lib/mail/rows";
  import { getListErrorMeta } from "#lib/mail/list";
  import { actionScopeText, conversationScopeCount, hasGroupedConversation } from "#lib/mail/conversations";
  import { folderLabel } from "#lib/format";
  import { openMessageInWindow, connectMessageWindows } from "#lib/message-windows";
  import { toasts } from "#lib/toast.svelte";
  import { exportMessageNow, printMessageNow } from "#lib/message-actions";
  import type { ListRow, SearchScope } from "#lib/types";
  import { listKeyAction } from "#lib/list-actions";
  import { dragBadgeText, dropTargetAt } from "#lib/drag-move";
  import { spamActions } from "#lib/spam";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import MessageListBar from "./MessageListBar.svelte";
  import ConversationRow from "./ConversationRow.svelte";
  import MessageRow, { domId } from "./MessageRow.svelte";
  import { groupByDate } from "#lib/date-groups";
  import { view } from "#lib/view.svelte";
  import { flattenGroups, layoutOffsets, scrollTopToReveal, visibleRange, windowSections, OVERSCAN_ITEMS } from "#lib/virtual-list";
  import { ui } from "#lib/ui.svelte";
  import { subscriptionsUi } from "#lib/stores/subscriptions.svelte";
  import { seedFromMessage } from "#lib/rules";
  import { defaultOptions, hasCriteria, loadScope, saveScope, toFilters, type SearchOptions } from "#lib/search-all";

  let { searchInput = $bindable() }: { searchInput?: HTMLInputElement } = $props();

  function rowFolderRole(m: ListRow): string | null {
    const folder = rowFolderName(m);
    const role = mail.folderRole(rowAccountId(m), folder);
    if (role) return role;
    return folder.toUpperCase() === "INBOX" ? "inbox" : null;
  }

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

  /** Accounts whose sign-in was rejected, read when the list shows an error. */
  let paused = $state<string[]>([]);
  let reauthing = $state<string | null>(null);

  $effect(() => {
    if (!mail.list.listError && !mail.list.unifiedFailures.length) return;
    void api.authPausedAccounts().then((ids) => (paused = ids)).catch(() => (paused = []));
  });

  /** An OAuth account with a rejected sign-in: the banner signs it in again instead of retrying it. */
  function renewable(id: string): boolean {
    const account = mail.accounts.find(id);
    return !!account && showsSignInAgain(account, paused);
  }

  const renewId = $derived.by(() => {
    const ids = mail.list.unified ? mail.list.unifiedFailures.map((f) => f.accountId) : mail.list.current ? [mail.list.current.accountId] : [];
    return ids.find(renewable) ?? null;
  });

  async function signInAgain(accountId: string) {
    reauthing = accountId;
    try {
      await api.reauthAccount(accountId);
      paused = paused.filter((id) => id !== accountId);
      toasts.success(t("accounts.signedInAgain"));
    } catch (e) {
      // Cancelling is the user's own choice, so it is not reported as a failure.
      if (errorDetail(e) !== "cancelled") toasts.error(userMessage(e));
    } finally {
      reauthing = null;
    }
    await mail.refresh();
  }

  async function retryList() {
    if (mail.list.unified) {
      const authIds = mail.list.unifiedFailures.filter((f) => f.kind === "auth" && !renewable(f.accountId)).map((f) => f.accountId);
      await Promise.allSettled(authIds.map((id) => api.retryAccount(id)));
    } else if (
      mail.list.current &&
      !(listHostPaused && (getListErrorMeta(mail.list)?.retryAfter ?? 0) > 0)
    ) {
      await api.retryAccount(mail.list.current.accountId).catch(() => {});
    }
    await mail.refresh();
  }

  /** The row a keyboard or global menu anchors to: the cursor when the menu acts on it, else the menu's first row. */
  function anchorRow(rows: string[]): string {
    const cursor = mail.selection.cursorKey;
    return cursor !== null && rows.includes(cursor) ? cursor : rows[0];
  }

  /** Just below a row, from the virtual layout and the list's place on screen: the same whether or not the row is rendered. Kept inside the list. */
  function anchorOf(id: string): { x: number; y: number } {
    const rect = listEl?.getBoundingClientRect();
    const index = items.findIndex((item) => item.kind === "row" && item.row.id === id);
    if (!rect || index < 0) return { x: rect?.left ?? 0, y: rect?.top ?? 0 };
    const bottom = rect.top + offsets[index + 1] - scrollTop;
    return { x: rect.left + 24, y: Math.min(Math.max(bottom - 4, rect.top), rect.bottom) };
  }

  /** Where the open menu goes: the pointer's place, or (opened without one) just below its anchor row. */
  function menuPlace(menu: { at: { x: number; y: number } | null; rows: string[] }) {
    return menu.at ?? anchorOf(anchorRow(menu.rows));
  }
  const rowElement = (id: string) => listEl?.querySelector(`[id="${domId(id)}"]`) ?? null;

  // ---- Pointer gestures: a press on a row, then a drag that moves the selection to a folder ----
  // The list keeps pointer capture during a drag (it stays mounted while rows scroll in and out of the window), so the folder under the cursor comes from coordinates.
  let captured: { el: Element; id: number } | null = null;
  let badge = $state<{ x: number; y: number } | null>(null);

  function releaseCapture(pointerId?: number) {
    if (captured && (pointerId === undefined || captured.id === pointerId)) {
      try { captured.el.releasePointerCapture(captured.id); } catch { /* already released */ }
      captured = null;
    }
  }

  function press(event: PointerEvent, id: string) {
    suppressClick = false;
    mail.beginPointerMove(id, event.pointerId, event.clientX, event.clientY);
    releaseCapture();
  }

  // Once a drag starts, the list (not the row) takes the capture: it stays mounted while rows scroll in and out of the window.
  // A plain click keeps the row as its target, so nothing is captured on press.
  function captureDrag(pointerId: number) {
    if (captured || !listEl) return;
    try {
      listEl.setPointerCapture(pointerId);
      captured = { el: listEl, id: pointerId };
    } catch { /* capture is best-effort */ }
  }

  function choose(event: MouseEvent, id: string) {
    if (suppressClick) { suppressClick = false; return; }
    mail.clickRow(id, event.ctrlKey || event.metaKey, event.shiftKey);
  }

  function openInWindow(m: ListRow) {
    const ref = rowRef(m);
    if (!ref) return;
    if (mail.folderRole(ref.accountId, ref.folder) === "drafts") {
      void mail.resumeDraft(ref);
      return;
    }
    void openMessageInWindow(ref).catch((e) => toasts.error(userMessage(e)));
  }

  $effect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    void connectMessageWindows().then((off) => {
      if (alive) unlisten = off;
      else off();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  });

  function pointerMove(event: PointerEvent) {
    if (mail.updatePointerMove(event.pointerId, event.clientX, event.clientY)) {
      suppressClick = true;
      captureDrag(event.pointerId);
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
  const listHostPaused = $derived(Boolean(mail.list.listError) && getListErrorMeta(mail.list)?.kind === "host_paused");
  const unifiedHostPausedOnly = $derived(
    mail.list.unified &&
      mail.list.unifiedFailures.length > 0 &&
      mail.list.unifiedFailures.every((f) => f.kind === "host_paused"),
  );
  const chipOf = (m: ListRow) => {
    if (!mail.list.unified) return null;
    const id = rowAccountId(m);
    const a = mail.accounts.find(id);
    return { id, label: a ? accountChipLabel(a, mail.accounts.items) : "", email: a ? a.email : "" };
  };
  const showRecipients = $derived(folder?.role === "sent" || folder?.role === "drafts");
  const compact = $derived(view.density === "compact");
  const batch = $derived(mail.selection.selected.size > 1);
  const groups = $derived(groupByDate(mail.selection.visibleMessages));
  const rowCount = $derived(mail.selection.visibleMessages.length);

  // ---- Virtualisation: only the rows near the viewport are in the DOM; spacers stand in for the rest ----
  // Heights are the rendered ones once measured (below); the rest take the mean of the measured ones of their kind.
  // A measured height holds for one layout only: the density, the theme and the list width (layoutKey). When any of them
  // changes, every measured height is dropped at once (off-screen ones too), and the rendered rows are measured again.
  const ROW_HEIGHT = { comfortable: 88, compact: 32 };
  const GROUP_HEIGHT = 28;
  const NO_HEIGHTS: ReadonlyMap<string, number> = new Map();
  let viewportHeight = $state(0);
  let listWidth = $state(0);
  let scrollTop = $state(0);
  const layoutKey = $derived(`${view.density}:${theme.resolved.palette}:${Math.round(listWidth)}`);
  // Replaced as a whole, never patched: the offsets read it, so a new cache recomputes the layout.
  let measured = $state.raw<{ key: string; heights: ReadonlyMap<string, number> }>({ key: "", heights: NO_HEIGHTS });
  const items = $derived(flattenGroups(groups));
  const offsets = $derived.by(() => {
    const heights = measured.key === layoutKey ? measured.heights : NO_HEIGHTS;
    return layoutOffsets(items, heights, { row: ROW_HEIGHT[view.density], group: GROUP_HEIGHT });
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
    // Print and export act on one message: they are disabled for a multi-selection.
    const single = one ? messages[0] : undefined;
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
    const scopeHeading: MenuItem[] = (() => {
      if (!hasGroupedConversation(messages)) return [];
      const first = messages[0];
      const f = first ? mail.accounts.folder(first.ref.accountId, first.ref.folder) : mail.currentFolder;
      const folderName = f ? folderLabel(f) : (first?.ref.folder ?? mail.list.current?.folder ?? "");
      if (!folderName) return [];
      return [{ label: actionScopeText(conversationScopeCount(messages), folderName), heading: true, disabled: true }];
    })();
    return [
      ...scopeHeading,
      { label: t("compose.title.reply"), icon: "reply", disabled: !one, run: () => void mail.composeFor(row, "reply") },
      { label: t("compose.title.replyAll"), icon: "reply", disabled: !one, run: () => void mail.composeFor(row, "replyAll") },
      { label: t("compose.title.forward"), icon: "forward", disabled: !one, run: () => void mail.composeFor(row, "forward") },
      allSeen
        ? { label: t("messageList.menu.markUnread"), icon: "mail", separator: true, disabled: busy, run: () => void mail.setSeen(rows, false) }
        : { label: t("messageList.menu.markRead"), icon: "check", separator: true, disabled: busy, run: () => void mail.setSeen(rows, true) },
      { label: allFlagged ? t("messageList.menu.removeFlag") : t("messageList.menu.flag"), icon: "star", run: () => void mail.setFlagged(rows, !allFlagged) },
      { label: t("messageList.menu.archive"), icon: "archive", separator: true, disabled: busy, run: () => void mail.moveToSpecial("archive", rows) },
      ...(spam.spam ? [{ label: t("messageList.menu.reportSpam"), icon: "junk", disabled: busy, run: () => void mail.reportSpam(true, rows) }] : []),
      ...(spam.notSpam ? [{ label: t("messageList.menu.notSpam"), icon: "junk", disabled: busy, run: () => void mail.reportSpam(false, rows) }] : []),
      { label: t("reader.printPdf"), icon: "printer", disabled: !single, run: () => single && void printMessageNow(single.ref) },
      { label: t("reader.exportEml"), icon: "exportFile", disabled: !single, run: () => single && void exportMessageNow(single.ref) },
      {
        label: t("messageList.menu.moveTo"),
        icon: "move",
        disabled: busy,
        submenu: targets,
      },
      { label: t("messageList.menu.createRule"), icon: "settings", disabled: !ruleSeed, run: () => { if (ruleSeed) ui.ruleSeed = ruleSeed; } },
      ...(single?.from[0]?.email
        ? [
            {
              label: t("subscriptions.block"),
              icon: "junk",
              separator: true,
              run: () => void subscriptionsUi.blockSender(single.ref.accountId, single.from[0].email),
            },
            {
              label: t("subscriptions.moveAll"),
              icon: "move",
              disabled: subscriptionsUi.sweepSearching,
              run: () =>
                void subscriptionsUi.requestSweep(
                  single.ref.accountId,
                  single.from[0].email,
                  single.ref.folder,
                  "move",
                ),
            },
            {
              label: t("subscriptions.deleteAll"),
              icon: "trash",
              danger: true,
              disabled: subscriptionsUi.sweepSearching,
              run: () =>
                void subscriptionsUi.requestSweep(
                  single.ref.accountId,
                  single.from[0].email,
                  single.ref.folder,
                  "delete",
                ),
            },
          ]
        : []),
      { label: t("messageList.menu.delete"), icon: "trash", danger: true, separator: true, run: () => void mail.requestDelete(rows) },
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

  // A menu without a pointer anchors to its row, so the list reveals that row first (the cursor's, or a global menu's first row).
  $effect(() => {
    const menu = mail.ui.menu;
    if (!menu || menu.at) return;
    untrack(() => reveal(anchorRow(menu.rows)));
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
    const key = layoutKey;
    if (!listEl) return;
    const stored = untrack(() => measured);
    const current = stored.key === key ? stored.heights : NO_HEIGHTS;
    const found = new SvelteMap<string, number>();
    const record = (itemKey: string, el: Element | null | undefined) => {
      const height = el?.getBoundingClientRect().height ?? 0;
      if (height > 0 && current.get(itemKey) !== height) found.set(itemKey, height);
    };
    const heads = listEl.querySelectorAll<HTMLElement>(".group-head");
    windowed.sections.forEach((section, i) => {
      record(section.group.key, heads[i]);
      for (const item of section.rows) record(item.key, rowElement(item.row.id));
    });
    if (stored.key !== key || found.size) measured = { key, heights: new SvelteMap([...current, ...found]) };
  });

  // A row that renders outside the viewport is revealed once it has its real height.
  $effect(() => {
    void windowed;
    if (pendingReveal === null) return;
    const el = rowElement(pendingReveal);
    if (!el) return;
    pendingReveal = null;
    el.scrollIntoView({ block: "nearest" });
  });

  // Rows wrap at the list's width, so a width change is a new layout (layoutKey).
  $effect(() => {
    const el = listEl;
    if (!el) return;
    listWidth = el.clientWidth;
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => { listWidth = el.clientWidth; });
    observer.observe(el);
    return () => observer.disconnect();
  });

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

{#snippet recovery()}
  {#if renewId}
    {#if reauthing}
      <span class="spinner" aria-hidden="true"></span>
      <button class="btn quiet" type="button" onclick={() => void api.cancelSignIn().catch(() => {})}>{t("common.cancel")}</button>
    {:else}
      <button class="btn" type="button" onclick={() => { if (renewId) void signInAgain(renewId); }}>{t("accounts.signInAgain")}</button>
    {/if}
  {:else}
    <button class="btn" type="button" onclick={() => void retryList()}>{t("messageList.error.retry")}</button>
  {/if}
{/snippet}

<svelte:window onpointermove={pointerMove} onpointerup={pointerUp} onpointercancel={pointerCancel} onblur={() => { releaseCapture(); badge = null; mail.cancelPointerMove(); }} onkeydowncapture={onWindowKeydown} />

{#if badge && mail.ui.dragRows.length}
  <div class="drag-badge" style:left="{badge.x + 14}px" style:top="{badge.y + 14}px" aria-hidden="true">{dragBadgeText(mail.ui.dragRows.length)}</div>
{/if}

<section class="pane" aria-label={t("messageList.paneLabel")}>
  <MessageListBar
    bind:searchInput
    bind:query
    bind:options
    bind:filtersOpen
    inPane={true}
    onsearch={runSearch}
    onreset={resetFilters}
    onscope={setScope}
    onclear={clear}
  />

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -- the grid is the one tab stop of the list; rows are reached with the arrow keys (aria-activedescendant) -->
  <div
    class={["list", mail.ui.keyboardCursor && "kbd"]}
    bind:this={listEl}
    use:scrollEdge
    bind:clientHeight={viewportHeight}
    role="grid"
    aria-label={t("messageList.gridLabel")}
    aria-multiselectable="true"
    aria-rowcount={rowCount}
    tabindex="0"
    aria-activedescendant={activeRowId !== null ? domId(activeRowId) : undefined}
    aria-busy={mail.list.listLoading}
    onkeydown={onListKey}
    onfocus={(event) => { if (event.currentTarget.matches(":focus-visible")) mail.ui.keyboardCursor = true; }}
    onpointerdowncapture={() => { mail.ui.keyboardCursor = false; }}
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
      {#if listHostPaused}
        <div class="state" role="status">
          <Icon name="refresh" size={22} />
          <p class="state-title">{mail.list.listError}</p>
          {@render recovery()}
        </div>
      {:else}
        <div class="state error" role="alert">
          <Icon name="alert" size={22} />
          <p class="state-title">{t("messageList.error.title")}</p>
          <p class="state-detail">{mail.list.listError}</p>
          {@render recovery()}
        </div>
      {/if}
    {:else if !mail.list.current && !mail.list.unified}
      <div class="state"><p class="state-detail">{t("messageList.state.selectFolder")}</p></div>
    {:else if !mail.list.messages.length}
      {#if mail.list.unified && mail.list.unifiedFailures.length > 0}
        {#if unifiedHostPausedOnly}
          <div class="state" role="status">
            <Icon name="refresh" size={22} />
            <p class="state-detail">{mail.list.unifiedFailures.map((f) => `${mail.accounts.find(f.accountId)?.email || f.accountId}: ${userMessage(f)}`).join(" · ")}</p>
            {@render recovery()}
          </div>
        {:else}
          <div class="state error" role="alert">
            <Icon name="alert" size={22} />
            <p class="state-title">{t("messageList.error.title")}</p>
            <p class="state-detail">{mail.list.unifiedFailures.map((f) => `${mail.accounts.find(f.accountId)?.email || f.accountId}: ${userMessage(f)}`).join(" · ")}</p>
            {@render recovery()}
          </div>
        {/if}
      {:else}
        <div class="state">
          <Icon name={mail.list.searchActive ? "search" : "inbox"} size={22} />
          <p class="state-title">{mail.list.searchActive ? t("messageList.state.noMatches") : t("messageList.state.folderEmpty")}</p>
          {#if mail.list.searchActive}
            <button class="btn" type="button" onclick={clear}>{t("messageList.clearSearch")}</button>
          {/if}
        </div>
      {/if}
    {:else if !mail.selection.visibleMessages.length}
      <div class="state">
        <Icon name="search" size={22} />
        <p class="state-title">{t("messageList.state.noLoadedMatch")}</p>
        {#if mail.list.hasMore}
          <button class="btn" type="button" disabled={mail.list.loadingMore} onclick={() => mail.loadMore()}>{t("messageList.loadMore")}</button>
        {/if}
        <button class="btn quiet" type="button" onclick={() => mail.setQuickFilter("all")}>{t("messageList.state.showAll")}</button>
      </div>
    {:else}
      {#if windowed.leading > 0}<div class="spacer" style:height="{windowed.leading}px" aria-hidden="true"></div>{/if}
      {#each windowed.sections as section (section.group.key)}
      <div role="rowgroup" aria-label={section.group.label}>
        <div class="group-head" aria-hidden="true">{section.group.label}</div>
        {#if section.padBefore > 0}<div class="spacer" style:height="{section.padBefore}px" aria-hidden="true"></div>{/if}
        {#each section.rows as item (item.key)}
          {@const m = item.row}
          {#if m.state === "live" && m.conversation && m.conversation.count > 1}
            <ConversationRow
              message={m}
              rowIndex={item.rowIndex}
              {compact}
              {batch}
              {showRecipients}
              selected={mail.selection.selected.has(m.id)}
              cursor={mail.selection.cursorKey === m.id}
              open={mail.reader.openKey === m.id || mail.selection.selected.has(m.id)}
              account={chipOf(m)}
              folderRole={rowFolderRole(m)}
              showUnverifiedMarker={mail.prefs.listAuthenticityMarker}
              onpress={(event) => press(event, m.id)}
              onchoose={(event) => choose(event, m.id)}
              onopenwindow={() => openInWindow(m)}
              oncontext={(event) => mail.openMenu({ x: event.clientX, y: event.clientY }, m.id)}
              ontoggleflag={() => void mail.toggleFlagged([m.id])}
              ondelete={() => void mail.requestDelete([m.id])}
              onarchive={["archive", "drafts"].includes(rowFolderRole(m) ?? "") ? undefined : () => void mail.moveToSpecial("archive", [m.id])}
            />
          {:else}
            <MessageRow
              message={m}
              rowIndex={item.rowIndex}
              {compact}
              {batch}
              {showRecipients}
              selected={mail.selection.selected.has(m.id)}
              cursor={mail.selection.cursorKey === m.id}
              open={mail.reader.openKey === m.id || mail.selection.selected.has(m.id)}
              account={chipOf(m)}
              folderRole={rowFolderRole(m)}
              showUnverifiedMarker={mail.prefs.listAuthenticityMarker}
              onpress={(event) => press(event, m.id)}
              onchoose={(event) => choose(event, m.id)}
              onopenwindow={() => openInWindow(m)}
              oncontext={(event) => mail.openMenu({ x: event.clientX, y: event.clientY }, m.id)}
              ontoggleflag={() => void mail.toggleFlagged([m.id])}
              ondelete={() => void mail.requestDelete([m.id])}
              onarchive={["archive", "drafts"].includes(rowFolderRole(m) ?? "") ? undefined : () => void mail.moveToSpecial("archive", [m.id])}
            />
          {/if}
        {/each}
        {#if section.padAfter > 0}<div class="spacer" style:height="{section.padAfter}px" aria-hidden="true"></div>{/if}
      </div>
      {/each}
      {#if windowed.trailing > 0}<div class="spacer" style:height="{windowed.trailing}px" aria-hidden="true"></div>{/if}
      <div bind:this={sentinel} class="sentinel"></div>
      {#if mail.list.hasMore}
        <div class="more">
          <button class="btn quiet" type="button" disabled={mail.list.loadingMore} onclick={() => mail.loadMore()}>
            {#if mail.list.loadingMore}<span class="spinner"></span> {t("messageList.loading")}{:else}{t("messageList.loadMore")}{/if}
          </button>
        </div>
      {/if}
    {/if}
  </div>
</section>

{#if mail.ui.menu}
  {@const place = menuPlace(mail.ui.menu)}
  <Menu x={place.x} y={place.y} items={menuItems(mail.ui.menu.rows)} label={t("messageList.menuLabel")} emptyLabel={t("messageList.noFolders")} onclose={() => mail.closeMenu()} />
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
    margin-bottom: var(--radius-pane, 0px);
    padding: 0;
    scroll-padding-top: 28px;
    --scroll-fade-bg: var(--pane-list-bg);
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
