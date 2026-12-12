// Selection, anchor, cursor, the quick filter and the context-menu target. All of them hold row ids
// (= `refKey`s); `replaceRows` (list.ts) drops whatever no longer exists after any list replacement.
import { SvelteSet } from "svelte/reactivity";
import { selectRow as selectInList } from "../selection";
import { actionRows, filterMessages, type QuickFilter } from "../list-actions";
import type { ListRow } from "../types";
import type { MailStore } from "../store.svelte";
import { isActionable } from "./rows";

/** The loaded messages after the quick filter; the open message stays so it does not vanish when read. */
export function visibleMessages(s: MailStore): ListRow[] {
  return filterMessages(s.messages, s.quickFilter, (m) => s.reader.openKey !== null && m.id === s.reader.openKey);
}

/** Replaces the selection (always a new set, so readers of `s.selected` react). */
export function setSelected(s: MailStore, ids: Iterable<string>) {
  s.selected = new SvelteSet(ids);
}

/** Keeps only the selected rows that satisfy `keep`. */
export function retainSelected(s: MailStore, keep: (id: string) => boolean) {
  if ([...s.selected].some((id) => !keep(id))) setSelected(s, [...s.selected].filter(keep));
}

export function setQuickFilter(s: MailStore, filter: QuickFilter) {
  s.quickFilter = filter;
  const visible = new Set(visibleMessages(s).map((m) => m.id));
  retainSelected(s, (id) => visible.has(id));
  if (s.selectionAnchor !== null && !visible.has(s.selectionAnchor)) s.selectionAnchor = null;
  if (s.cursorKey !== null && !visible.has(s.cursorKey)) s.cursorKey = null;
}

export function selectAllVisible(s: MailStore) {
  const ids = s.visibleMessages.map((m) => m.id);
  setSelected(s, ids);
  s.selectionAnchor = ids[0] ?? null;
}

export function clearSelection(s: MailStore) {
  setSelected(s, []);
  s.selectionAnchor = null;
}

export function selectRow(s: MailStore, key: string, toggle: boolean, range: boolean) {
  const next = selectInList(s.visibleMessages.map((m) => m.id), s.selected, s.selectionAnchor, key, toggle, range, s.visibleIndex);
  setSelected(s, next.selected);
  s.selectionAnchor = next.anchor;
}

export function clickRow(s: MailStore, key: string, toggle: boolean, range: boolean) {
  if (toggle || range) {
    // Ctrl+click after opening a message selects both, as in desktop mail clients.
    const opened = s.reader.openKey;
    if (toggle && !s.selected.size && opened !== null && opened !== key) setSelected(s, [opened]);
    selectRow(s, key, toggle, range);
    return;
  }
  // A plain click only opens the message; it never starts a multi-selection.
  setSelected(s, []);
  s.selectionAnchor = key;
  void s.open(key);
}

export function moveCursor(s: MailStore, delta: number) {
  const visible = s.visibleMessages;
  if (!visible.length) return;
  const i = s.cursorKey === null ? -1 : (s.visibleIndex.get(s.cursorKey) ?? -1);
  const next = i < 0 ? (delta > 0 ? 0 : visible.length - 1) : Math.min(visible.length - 1, Math.max(0, i + delta));
  s.cursorKey = visible[next].id;
  if (next >= visible.length - 5) void s.loadMore();
}

/**
 * Shift+Up/Down: moves the cursor and selects from the anchor to it, as Shift+click does. The range starts
 * at the anchor of an earlier click, else at the cursor row, else at the open message.
 */
export function extendSelection(s: MailStore, delta: number) {
  const start = s.cursorKey ?? s.reader.openKey;
  if (start === null) {
    moveCursor(s, delta);
    if (s.cursorKey !== null) selectRow(s, s.cursorKey, false, false);
    return;
  }
  if (s.selectionAnchor === null || !s.visibleIndex.has(s.selectionAnchor)) s.selectionAnchor = start;
  s.cursorKey = start;
  moveCursor(s, delta);
  if (s.cursorKey !== null) selectRow(s, s.cursorKey, false, true);
}

/** The single account all given rows belong to, or null (a row that is not live belongs to no action). */
export function rowsAccount(s: MailStore, keys: string[]): string | null {
  const accounts = new Set<string>();
  for (const key of keys) {
    const row = s.find(key);
    if (!isActionable(row)) return null;
    accounts.add(row.ref.accountId);
  }
  return accounts.size === 1 ? [...accounts][0] : null;
}

/**
 * Context menu on a row: acts on the selection when the row is part of it, else on that row.
 * `at` is where the pointer was; `null` anchors the menu to the row's element (the keyboard).
 */
export function openMenu(s: MailStore, at: { x: number; y: number } | null, key: string) {
  s.cursorKey = key;
  if (!isActionable(s.find(key))) return; // display-only until the server list replaces it
  s.loadMissingFolders();
  s.ui.menu = { at, rows: actionRows(key, s.selected) };
}

export function closeMenu(s: MailStore) {
  s.ui.menu = null;
}

/** The keyboard "Move to…": on the selection when there is one (as every keyboard action), else on the cursor row. */
export function requestMoveMenu(s: MailStore) {
  const cursor = s.cursorKey;
  const anchor = s.selected.size ? (cursor !== null && s.selected.has(cursor) ? cursor : [...s.selected][0]) : cursor;
  if (anchor !== null) openMenu(s, null, anchor);
}
