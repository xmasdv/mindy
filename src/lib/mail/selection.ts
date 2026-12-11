// Selection, anchor, cursor, the quick filter and the context-menu target. All of them hold row ids
// (= refs); `replaceRows` (list.ts) drops whatever no longer exists after any list replacement.
import { selectRow as selectInList } from "../selection";
import { actionRows, filterMessages, type QuickFilter } from "../list-actions";
import type { MessageSummary } from "../types";
import type { MailStore } from "../store.svelte";
import { rowKey } from "./rows";

/** The loaded messages after the quick filter; the open message stays so it does not vanish when read. */
export function visibleMessages(s: MailStore): MessageSummary[] {
  return filterMessages(s.messages, s.quickFilter, (m) => s.openKey !== null && rowKey(m) === s.openKey);
}

export function setQuickFilter(s: MailStore, filter: QuickFilter) {
  s.quickFilter = filter;
  const visible = new Set(visibleMessages(s).map(rowKey));
  s.selectedRows = s.selectedRows.filter((key) => visible.has(key));
  if (s.selectionAnchor !== null && !visible.has(s.selectionAnchor)) s.selectionAnchor = null;
  if (s.cursorKey !== null && !visible.has(s.cursorKey)) s.cursorKey = null;
}

export function selectAllVisible(s: MailStore) {
  const keys = visibleMessages(s).map(rowKey);
  s.selectedRows = keys;
  s.selectionAnchor = keys[0] ?? null;
}

export function clearSelection(s: MailStore) {
  s.selectedRows = [];
  s.selectionAnchor = null;
}

export function selectRow(s: MailStore, key: number, toggle: boolean, range: boolean) {
  const next = selectInList(visibleMessages(s).map(rowKey), s.selectedRows, s.selectionAnchor, key, toggle, range);
  s.selectedRows = next.selected;
  s.selectionAnchor = next.anchor;
}

export function clickRow(s: MailStore, key: number, toggle: boolean, range: boolean) {
  if (toggle || range) {
    // Ctrl+click after opening a message selects both, as in desktop mail clients.
    const opened = s.openKey;
    if (toggle && !s.selectedRows.length && opened !== null && opened !== key) s.selectedRows = [opened];
    selectRow(s, key, toggle, range);
    return;
  }
  // A plain click only opens the message; it never starts a multi-selection.
  s.selectedRows = [];
  s.selectionAnchor = key;
  void s.open(key);
}

export function moveCursor(s: MailStore, delta: number) {
  const visible = visibleMessages(s);
  if (!visible.length) return;
  const i = visible.findIndex((m) => rowKey(m) === s.cursorKey);
  const next = i < 0 ? (delta > 0 ? 0 : visible.length - 1) : Math.min(visible.length - 1, Math.max(0, i + delta));
  s.cursorKey = rowKey(visible[next]);
  if (next >= visible.length - 5) void s.loadMore();
}

/** The single account all given rows belong to, or null. */
export function rowsAccount(s: MailStore, keys: number[]): string | null {
  const accounts = new Set<string>();
  for (const key of keys) {
    const ref = s.find(key)?.ref;
    if (!ref || s.find(key)?.cached) return null;
    accounts.add(ref.accountId);
  }
  return accounts.size === 1 ? [...accounts][0] : null;
}

/** Context menu on a row: acts on the selection when the row is part of it, else on that row. */
export function openMenu(s: MailStore, x: number, y: number, key: number) {
  s.cursorKey = key;
  const m = s.find(key);
  if (!m?.ref || m.cached) return; // display-only until the server list replaces it
  s.loadMissingFolders();
  s.menu = { x, y, rows: actionRows(key, s.selectedRows) };
}

export function closeMenu(s: MailStore) {
  s.menu = null;
}

/** Ctrl+Shift+V: asks the list to open its "Move to…" menu on the cursor row. */
export function requestMoveMenu(s: MailStore) {
  if (s.cursorKey !== null) s.moveMenuRequest = { row: s.cursorKey };
}
