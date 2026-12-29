<script lang="ts">
  import { t, tp } from "#lib/i18n";
  import { modals } from "#lib/modal-state.svelte";
  import AddAccountDialog from "#lib/components/AddAccountDialog.svelte";
  import MessageList from "#lib/components/MessageList.svelte";
  import Reader from "#lib/components/Reader.svelte";
  import SettingsDialog from "#lib/components/SettingsDialog.svelte";
  import CreateRuleDialog from "#lib/components/CreateRuleDialog.svelte";
  import Sidebar from "#lib/components/Sidebar.svelte";
  import SpecialFoldersDialog from "#lib/components/SpecialFoldersDialog.svelte";
  import Toasts from "#lib/components/Toasts.svelte";
  import Welcome from "#lib/components/Welcome.svelte";
  import CommandPalette from "#lib/components/CommandPalette.svelte";
  import ShortcutsDialog from "#lib/components/ShortcutsDialog.svelte";
  import { blocksWebViewDefault, matchShortcut } from "#lib/shortcuts";
  import { keyboard } from "#lib/keyboard.svelte";
  import { keyboardRows } from "#lib/list-actions";
  import { printMessageNow } from "#lib/message-actions";
  import ConfirmDialog from "#lib/components/ConfirmDialog.svelte";
  import SubscriptionsView from "#lib/components/SubscriptionsView.svelte";
  import SweepDialog from "#lib/components/SweepDialog.svelte";
  import UnsubscribeDialog from "#lib/components/UnsubscribeDialog.svelte";
  import { mail } from "#lib/store.svelte";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { subscriptionsUi } from "#lib/stores/subscriptions.svelte";
  import ContactCardHost from "#lib/components/ContactCardHost.svelte";
  import { onContactsAction, watchContactsWindow } from "#lib/contacts/window-bridge";
  import { loadSidebarCollapsed } from "#lib/stores/prefs.svelte";
  import { ui } from "#lib/ui.svelte";
  import { view } from "#lib/view.svelte";
  import { onMount } from "svelte";
  import { api } from "#lib/api";
  import { connectShell } from "#lib/app-shell";

  // UI preferences only (pane widths). Mail data is never written to storage (S4).
  const PREFS_KEY = "mindy.ui.panes";
  let sidebarWidth = $state(248);
  let listWidth = $state(380);
  let searchInput = $state<HTMLInputElement>();

  // Hidden reading pane: the reader replaces the list while a message is open.
  const showList = $derived(view.pane !== "hidden" || mail.reader.openKey === null);
  const showReader = $derived(view.pane !== "hidden" || mail.reader.openKey !== null);
  // Below this window width the sidebar becomes an icon rail (expandable).
  const NARROW_BELOW = 1150;
  const RAIL_WIDTH = 48;
  const MIN_SIDEBAR = 180;
  const MIN_LIST = 260;
  const MIN_READER = 360;
  let windowWidth = $state(1280);
  let navOpen = $state(false);
  let resizing = $state(false);
  const narrow = $derived(windowWidth < NARROW_BELOW);
  const rail = $derived(mail.prefs.sidebarCollapsed || (narrow && !navOpen));
  const rawNavWidth = $derived(rail ? RAIL_WIDTH : sidebarWidth);
  const navWidth = $derived(
    view.pane === "right" && !rail
      ? Math.min(rawNavWidth, Math.max(MIN_SIDEBAR, windowWidth - MIN_LIST - MIN_READER))
      : rawNavWidth,
  );
  const effectiveListWidth = $derived(
    view.pane === "right"
      ? Math.min(listWidth, Math.max(MIN_LIST, windowWidth - navWidth - MIN_READER))
      : listWidth,
  );
  const gridColumns = $derived(
    view.pane === "right" ? `${navWidth}px 0 ${effectiveListWidth}px 0 minmax(0, 1fr)` : `${navWidth}px 0 minmax(0, 1fr)`,
  );
  const gridRows = $derived(view.pane === "bottom" ? "minmax(180px, 42%) minmax(220px, 1fr)" : "minmax(0, 1fr)");

  onMount(() => {
    mail.prefs.sidebarCollapsed = loadSidebarCollapsed();
    try {
      const saved = JSON.parse(localStorage.getItem(PREFS_KEY) ?? "null") as { sidebar?: number; list?: number } | null;
      if (saved?.sidebar) sidebarWidth = clamp(saved.sidebar, 180, 420);
      if (saved?.list) listWidth = clamp(saved.list, 280, 640);
    } catch {
      /* ignore malformed preferences */
    }
    void mail.init();
    void contacts.loadSettings().catch(() => {});
    // The address book feeds the recipient list and the top search ("Contacts" while typing).
    void contacts.ensureLoaded();
    // Favourites and edits made in the contacts window show here after this window regains focus.
    const stopContactsFocus = contacts.watchFocus();
    // Tray and notification clicks; cleaned up if the page is torn down.
    const shell = connectShell(mail);
    // The contacts window asks this window to write to an address or to search its mail.
    // Learns when the contacts window is listening, so actions sent to it are not lost.
    const stopWatchingContacts = watchContactsWindow();
    const offContacts = onContactsAction((action) => {
      // "show" and "search" are for the contacts window; this window only acts on write and searchMail.
      if (action.kind === "show" || action.kind === "search") return;
      if (action.kind === "searchMail") {
        mail.search(action.address.email);
        return;
      }
      mail.composeTo(action.address);
    });
    return () => {
      void shell.then((off) => off());
      offContacts();
      stopWatchingContacts();
      stopContactsFocus();
    };
  });

  // The tray tooltip shows the unread total across inboxes.
  $effect(() => {
    void api.setTrayUnread(mail.accounts.unifiedUnseen).catch(() => {});
  });

  function clamp(v: number, min: number, max: number) {
    return Math.min(max, Math.max(min, v));
  }

  function savePrefs() {
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify({ sidebar: sidebarWidth, list: listWidth }));
    } catch {
      /* storage unavailable */
    }
  }

  function toggleSidebar() {
    if (rail) {
      mail.prefs.setSidebarCollapsed(false);
      if (narrow) navOpen = true;
    } else if (narrow) {
      navOpen = false;
    } else {
      mail.prefs.setSidebarCollapsed(true);
    }
  }

  function startResize(which: "sidebar" | "list", event: PointerEvent) {
    event.preventDefault();
    resizing = true;
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    const startX = event.clientX;
    const startWidth = which === "sidebar" ? sidebarWidth : listWidth;
    const move = (e: PointerEvent) => {
      const w = startWidth + e.clientX - startX;
      if (which === "sidebar") sidebarWidth = clamp(w, 180, 420);
      else listWidth = clamp(w, 280, 640);
    };
    const up = () => {
      resizing = false;
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", up);
      savePrefs();
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", up);
  }

  function resizeByKey(which: "sidebar" | "list", event: KeyboardEvent) {
    const step = event.shiftKey ? 40 : 10;
    const delta = event.key === "ArrowLeft" ? -step : event.key === "ArrowRight" ? step : 0;
    if (!delta) return;
    event.preventDefault();
    if (which === "sidebar") sidebarWidth = clamp(sidebarWidth + delta, 180, 420);
    else listWidth = clamp(listWidth + delta, 280, 640);
    savePrefs();
  }

  function isEditable(target: EventTarget | null) {
    const el = target as HTMLElement | null;
    return !!el?.closest?.("input, textarea, select, [contenteditable=''], [contenteditable='true']");
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) return;
    // Every dialog is a Modal, which owns the open-modal state; an inline reply is not one but still owns the keyboard.
    const modalOpen = modals.open || !!mail.composer.draft;
    const composerOnly = !!mail.composer.draft && !modals.open;
    const target = event.target as HTMLElement | null;
    const typing = isEditable(target);
    const match = matchShortcut(event, { typing, modalOpen, composerOnly }, keyboard.preset);
    if (!match) {
      // A preset can leave Ctrl+R, Ctrl+F… unmapped; the WebView's own action must still not run.
      if (blocksWebViewDefault(event)) event.preventDefault();
      return;
    }

    const modified = event.ctrlKey || event.metaKey || /^F\d+$/.test(event.key);
    // Plain keys on menus and focused controls keep their own meaning
    // (Enter on a button, arrows in a slider); j/k still move the list.
    if (!modified) {
      const onControl = !!target?.closest?.("button, a, summary, [role=slider]");
      const activation = match.id === "open" || (onControl && event.key.startsWith("Arrow"));
      if (modals.menuOpen || (onControl && activation)) return;
    }
    // Never let the WebView act on Ctrl+R (reload), Ctrl+F (find), Ctrl+N (new window), F5, …
    // Shortcuts with preventDefault: false (Ctrl+Z inside editors) keep native browser behavior.
    if (match.preventDefault && (modified || match.run)) event.preventDefault();
    if (!match.run) return;

    const cursor = mail.selection.cursorKey ?? mail.reader.openKey;
    const rows = keyboardRows(cursor, mail.selection.selected);
    switch (match.id) {
      case "newMessage":
        mail.startCompose("new");
        break;
      case "reply":
        mail.startCompose("reply");
        break;
      case "replyAll":
        mail.startCompose("replyAll");
        break;
      case "forward":
        mail.startCompose("forward");
        break;
      case "search":
        searchInput?.focus();
        searchInput?.select();
        break;
      case "refresh":
        if (mail.list.current || mail.list.unified) void mail.refresh();
        break;
      case "toggleRead":
        if (rows.length) void mail.toggleRead(rows);
        break;
      case "markRead":
      case "markUnread":
        if (rows.length) void mail.setSeen(rows, match.id === "markRead");
        break;
      case "toggleStar":
        if (rows.length) void mail.toggleFlagged(rows);
        break;
      case "archive":
        if (rows.length) void mail.moveToSpecial("archive", rows);
        break;
      case "move":
        // The message list opens its "Move to…" menu on the cursor row.
        if (cursor !== null) mail.requestMoveMenu();
        break;
      case "toggleSelect":
        if (mail.selection.cursorKey !== null) mail.selectRow(mail.selection.cursorKey, true, false);
        break;
      case "delete":
        if (rows.length) void mail.requestDelete(rows);
        break;
      case "undoMove":
        void mail.undoLastMove();
        break;
      case "print":
        // Prints as soon as a message is open, even while its body loads: printMessageNow fetches the message
        // itself, so it needs only the open ref. With no message open this is a no-op.
        if (mail.reader.openRef) void printMessageNow(mail.reader.openRef);
        break;
      case "next":
        mail.moveCursor(1);
        break;
      case "previous":
        mail.moveCursor(-1);
        break;
      case "open":
        if (mail.selection.cursorKey !== null) void mail.open(mail.selection.cursorKey);
        break;
      case "help":
        ui.shortcutsOpen = true;
        break;
      case "commandPalette":
        ui.paletteOpen = true;
        break;
      case "toggleSidebar":
        toggleSidebar();
        break;
      case "contacts":
        void contacts.openWindow();
        break;
      case "closeDialog":
        if (mail.reader.openKey !== null) mail.closeReader();
        break;
    }
  }
</script>

<svelte:window {onkeydown} bind:innerWidth={windowWidth} />

{#if !mail.accounts.loaded}
  <div class="boot" aria-busy="true" aria-label={t("shell.loading")}></div>
{:else if !mail.accounts.items.length}
  <Welcome />
{:else}
  <div class={["shell", resizing && "resizing"]} style:grid-template-columns={gridColumns} style:grid-template-rows={gridRows}>
    <div class="slot" style:grid-column="1" style:grid-row="1 / -1"><Sidebar {rail} ontoggle={toggleSidebar} /></div>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -- a focusable window splitter (ARIA separator pattern): arrow keys resize, the pointer drags -->
    <div
      class={["splitter", rail && "off"]}
      role="separator"
      aria-orientation="vertical"
      aria-label={t("shell.resizeFolders")}
      aria-valuenow={sidebarWidth}
      aria-valuemin={180}
      aria-valuemax={420}
      tabindex={rail ? -1 : 0}
      style:grid-column="2"
      style:grid-row="1 / -1"
      onpointerdown={(e) => startResize("sidebar", e)}
      onkeydown={(e) => resizeByKey("sidebar", e)}
    ></div>
    {#if subscriptionsUi.viewOpen}
      <div class="slot content-slot" style:grid-column="3 / -1" style:grid-row="1 / -1">
        <SubscriptionsView />
      </div>
    {:else}
    <div class={["slot", "content-slot", view.pane !== "right" && "at-window-edge"]} style:grid-column="3" style:grid-row="1" style:display={showList ? null : "none"}><MessageList bind:searchInput /></div>
    {#if view.pane === "right"}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -- a focusable window splitter (ARIA separator pattern): arrow keys resize, the pointer drags -->
    <div
      class="splitter"
      style:grid-column="4"
      role="separator"
      aria-orientation="vertical"
      aria-label={t("shell.resizeList")}
      aria-valuenow={listWidth}
      aria-valuemin={280}
      aria-valuemax={640}
      tabindex="0"
      onpointerdown={(e) => startResize("list", e)}
      onkeydown={(e) => resizeByKey("list", e)}
    ></div>
    {/if}
    {#if showReader}
      <div
        class={["slot", "content-slot", view.pane === "bottom" && "below"]}
        style:grid-column={view.pane === "right" ? "5" : "3"}
        style:grid-row={view.pane === "bottom" ? "2" : "1"}
      ><Reader /></div>
    {/if}
    {/if}
  </div>
{/if}

{#if mail.ui.addAccountOpen}
  <AddAccountDialog onclose={(added) => {
    const returnToSettings = mail.ui.closeAddAccount() && !added;
    if (returnToSettings) ui.settingsOpen = true;
  }} />
{/if}

{#if ui.settingsOpen}
  <SettingsDialog onclose={() => (ui.settingsOpen = false)} />
{/if}

{#if ui.ruleSeed}
  {#key ui.ruleSeed}
    <CreateRuleDialog seed={ui.ruleSeed} onclose={() => (ui.ruleSeed = null)} />
  {/key}
{/if}

{#if ui.shortcutsOpen}
  <ShortcutsDialog onclose={() => (ui.shortcutsOpen = false)} />
{/if}

{#if ui.paletteOpen}
  <CommandPalette onclose={() => (ui.paletteOpen = false)} ontoggleSidebar={toggleSidebar} />
{/if}

<ContactCardHost />

{#if mail.ui.specialDialog}
  {#key mail.ui.specialDialog}
    <SpecialFoldersDialog accountId={mail.ui.specialDialog.accountId} focus={mail.ui.specialDialog.focus} asking={mail.ui.specialDialog.asking} onclose={(saved) => mail.closeSpecialFolders(saved)} />
  {/key}
{/if}

{#if mail.pendingDeleteCounts}
  {@const { permanent, moved } = mail.pendingDeleteCounts}
  {@const baseMessage = tp("delete.confirm.message", permanent)}
  <ConfirmDialog
    title={t("delete.confirm.title")}
    message={moved ? `${baseMessage} ${tp("delete.confirm.alsoMoved", moved)}` : baseMessage}
    confirmLabel={t("delete.confirm.button", { count: permanent })}
    danger
    onconfirm={() => void mail.confirmDelete()}
    oncancel={() => mail.cancelDelete()}
  />
{/if}

<UnsubscribeDialog />
<SweepDialog />
<Toasts />

<style>
  .boot {
    height: calc(100vh - var(--window-clip-bottom, 0px));
    background: var(--canvas-content);
  }
  .shell {
    display: grid;
    height: calc(100vh - var(--window-clip-bottom, 0px));
    overflow: hidden;
    transition: grid-template-columns var(--dur-fast) var(--ease);
  }
  .shell.resizing {
    transition: none;
  }
  @media (prefers-reduced-motion: reduce) {
    .shell {
      transition: none;
    }
  }
  .shell > :global(*) {
    min-height: 0;
  }
  .slot {
    min-width: 0;
    min-height: 0;
    height: 100%;
    overflow: hidden;
  }
  .content-slot {
    padding: var(--pane-inset) calc(var(--pane-gap) / 2);
  }
  .content-slot:last-child {
    padding-inline-end: var(--pane-inset);
  }
  .slot.below {
    border-top: 1px solid var(--pane-border);
    padding-top: 0;
  }
  .splitter {
    position: relative;
    z-index: 2;
    width: 0;
    border-inline-start: 1px solid var(--pane-border);
    outline: none;
  }
  .splitter.off {
    pointer-events: none;
  }
  .splitter.off::after {
    display: none;
  }
  /* Reader typography and padding: subject 21px, article padding scales with the pane width. */
  .shell .slot :global(article) {
    padding-inline: clamp(var(--space-4), 4vw, var(--space-8));
  }
  .shell .slot :global(h2.subject) {
    font-size: var(--text-subject);
  }
  .splitter::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: -4px;
    width: 8px;
    cursor: col-resize;
    transition: background-color var(--dur-fast) var(--ease);
  }
  .splitter:hover::after,
  .splitter:focus-visible::after {
    background: color-mix(in srgb, var(--selection-edge) 35%, transparent);
  }
  .splitter:focus-visible::after {
    box-shadow: inset 0 0 0 2px var(--border-focus);
  }
</style>
