// Selection, anchor, cursor, the quick filter and the context-menu target. All of them hold row ids
// (= `refKey`s); `replaceRows` (list.ts) drops whatever no longer exists after any list replacement.
import { selectRow as selectInList } from "../selection";
import { actionRows, matchesQuickFilter, type QuickFilter } from "../list-actions";
import type { ComposeStore } from "../stores/compose.svelte";
import type { ListStore } from "../stores/list.svelte";
import type { ReaderStore } from "../stores/reader.svelte";
import type { SelectionStore } from "../stores/selection.svelte";
import type { UiStore } from "../stores/ui.svelte";
import { isActionable } from "./rows";

/** What the selection reads and writes: the list, the selection, the menu and the open message, and the flows it hands work to. */
export interface SelectionContext {
  readonly composer: ComposeStore;
  readonly list: ListStore;
  readonly reader: ReaderStore;
  readonly selection: SelectionStore;
  readonly ui: UiStore;
  loadMissingFolders(): void;
  loadMore(): Promise<void>;
  open(key: string): Promise<void>;
}

export function setQuickFilter(s: SelectionContext, filter: QuickFilter) {
  const openKey = s.reader.openKey;
  const openRow = openKey !== null ? s.list.find(openKey) : undefined;
  if (filter === "all" || openKey === null) {
    s.selection.keptOpenKey = null;
  } else if (openRow !== undefined && matchesQuickFilter(openRow, filter)) {
    s.selection.keptOpenKey = openKey;
  } else if (s.composer.inlineOpen) {
    // Inline reply/forward belongs to the open message; pop-out lives on ComposeController, so keep the reader open.
    s.selection.keptOpenKey = openKey;
  } else {
    s.selection.keptOpenKey = null;
    s.reader.close();
  }
  s.selection.quickFilter = filter;
  const visible = new Set(s.selection.visibleMessages.map((m) => m.id));
  s.selection.retain((id) => visible.has(id));
  if (s.selection.selectionAnchor !== null && !visible.has(s.selection.selectionAnchor)) s.selection.selectionAnchor = null;
  if (s.selection.cursorKey !== null && !visible.has(s.selection.cursorKey)) s.selection.cursorKey = null;
}

export function selectAllVisible(s: SelectionContext) {
  const ids = s.selection.visibleMessages.map((m) => m.id);
  s.selection.replace(ids);
  s.selection.selectionAnchor = ids[0] ?? null;
}

export function clearSelection(s: SelectionContext) {
  s.selection.replace([]);
  s.selection.selectionAnchor = null;
}

export function selectRow(s: SelectionContext, key: string, toggle: boolean, range: boolean) {
  const next = selectInList(s.selection.visibleMessages.map((m) => m.id), s.selection.selected, s.selection.selectionAnchor, key, toggle, range, s.selection.visibleIndex);
  s.selection.replace(next.selected);
  s.selection.selectionAnchor = next.anchor;
}

export function clickRow(s: SelectionContext, key: string, toggle: boolean, range: boolean) {
  if (toggle || range) {
    // Ctrl+click after opening a message selects both, as in desktop mail clients.
    const opened = s.reader.openKey;
    if (toggle && !s.selection.selected.size && opened !== null && opened !== key) s.selection.replace([opened]);
    selectRow(s, key, toggle, range);
    return;
  }
  // A plain click only opens the message; it never starts a multi-selection.
  s.selection.replace([]);
  s.selection.selectionAnchor = key;
  void s.open(key);
}

export function moveCursor(s: SelectionContext, delta: number) {
  const visible = s.selection.visibleMessages;
  if (!visible.length) return;
  const i = s.selection.cursorKey === null ? -1 : (s.selection.visibleIndex.get(s.selection.cursorKey) ?? -1);
  const next = i < 0 ? (delta > 0 ? 0 : visible.length - 1) : Math.min(visible.length - 1, Math.max(0, i + delta));
  s.selection.cursorKey = visible[next].id;
  if (next >= visible.length - 5) void s.loadMore();
}

/**
 * Shift+Up/Down: moves the cursor and selects from the anchor to it, as Shift+click does. The range starts
 * at the anchor of an earlier click, else at the cursor row, else at the open message.
 */
export function extendSelection(s: SelectionContext, delta: number) {
  const start = s.selection.cursorKey ?? s.reader.openKey;
  if (start === null) {
    moveCursor(s, delta);
    if (s.selection.cursorKey !== null) selectRow(s, s.selection.cursorKey, false, false);
    return;
  }
  if (s.selection.selectionAnchor === null || !s.selection.visibleIndex.has(s.selection.selectionAnchor)) s.selection.selectionAnchor = start;
  s.selection.cursorKey = start;
  moveCursor(s, delta);
  if (s.selection.cursorKey !== null) selectRow(s, s.selection.cursorKey, false, true);
}

/** The single account all given rows belong to, or null (a row that is not live belongs to no action). */
export function rowsAccount(s: SelectionContext, keys: string[]): string | null {
  const accounts = new Set<string>();
  for (const key of keys) {
    const row = s.list.find(key);
    if (!isActionable(row)) return null;
    accounts.add(row.ref.accountId);
  }
  return accounts.size === 1 ? [...accounts][0] : null;
}

/**
 * Context menu on a row: acts on the selection when the row is part of it, else on that row.
 * `at` is where the pointer was; `null` anchors the menu to the row's element (the keyboard).
 */
export function openMenu(s: SelectionContext, at: { x: number; y: number } | null, key: string) {
  s.selection.cursorKey = key;
  if (!isActionable(s.list.find(key))) return; // display-only until the server list replaces it
  s.loadMissingFolders();
  s.ui.menu = { at, rows: actionRows(key, s.selection.selected) };
}

export function closeMenu(s: SelectionContext) {
  s.ui.menu = null;
}

/** The keyboard "Move to…": on the selection when there is one (as every keyboard action), else on the cursor row. */
export function requestMoveMenu(s: SelectionContext) {
  const cursor = s.selection.cursorKey;
  const anchor = s.selection.selected.size ? (cursor !== null && s.selection.selected.has(cursor) ? cursor : [...s.selection.selected][0]) : cursor;
  if (anchor !== null) openMenu(s, null, anchor);
}
