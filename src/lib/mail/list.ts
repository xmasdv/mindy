// The message list: folder pages, search, the unified views, the header-index (cached) head start,
// and the single place a list is replaced (`replaceRows`), which reconciles every piece of state
// that points at rows.
import { api, PAGE_SIZE } from "../api";
import { userMessage } from "../errors";
import { hasCriteria } from "../search-all";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { sameFolder, type ListRow, type SearchFilters, type SearchScope } from "../types";
import type { MailStore, UnifiedView } from "../store.svelte";
import { cancelGesture, checkGesture } from "./drag";
import { byNewest, folderRows, indexRows, isActionable, reconcile, unifiedRows } from "./rows";
import { retainSelected } from "./selection";

/**
 * Replaces the list on screen. EVERY replacement goes through here: selection, anchor, cursor,
 * the open message, the context menu, the drag gesture and the pending delete prompt survive
 * only when their row (same ref) is still in the new list; anything else is dropped.
 */
export function replaceRows(s: MailStore, next: ListRow[]) {
  const kept = reconcile(s.messages, next);
  s.listRevision++;
  s.messages = next;
  retainSelected(s, (id) => kept.has(id));
  if (s.selectionAnchor !== null && !kept.has(s.selectionAnchor)) s.selectionAnchor = null;
  if (s.cursorKey !== null && !kept.has(s.cursorKey)) s.cursorKey = null;
  // A message that is only a header-index row now (its account failed) must not stay readable.
  if (s.openKey !== null && !(kept.has(s.openKey) && isActionable(s.find(s.openKey)))) s.closeReader();
  if (s.menu && !s.menu.rows.every((key) => kept.has(key))) s.menu = null;
  if (s.pending && !s.pending.groups.every((g) => g.keys.every((key) => kept.has(key)))) s.pending = null;
  checkGesture(s, kept);
}

/**
 * A background refresh: the fresh first page replaces the part of the list it covers; the later pages already
 * loaded stay. Returns the merged rows and how many older rows were kept, or null when the list cannot be
 * merged (not all rows are live: cached or display rows) and must be replaced outright.
 */
function mergeFirstPage(old: ListRow[], fresh: ListRow[], complete: boolean): { rows: ListRow[]; kept: number } | null {
  if (!old.every(isActionable)) return null;
  const oldest = fresh.at(-1);
  const ids = new Set(fresh.map((m) => m.id));
  // Rows inside page 1's range that the page no longer has are gone from the server: reconcile drops them.
  const kept = complete || !oldest ? [] : old.filter((m) => !ids.has(m.id) && byNewest(m, oldest) > 0);
  return { rows: [...fresh, ...kept].sort(byNewest), kept: kept.length };
}

export function resetList(s: MailStore) {
  s.listToken++;
  s.viewEpoch++;
  s.quickFilter = "all";
  s.cancelPointerMove();
  s.closeReader();
  replaceRows(s, []);
  s.total = 0;
  s.page = 0;
  s.listError = null;
  s.listLoading = false;
  s.loadingMore = false;
  s.syncError = null;
  s.listValidity = null;
  s.unifiedCursor = null;
  s.unifiedFailures = [];
}

/** Searches every account at once and shows the hits as the virtual "Search results" view. */
export async function searchAll(s: MailStore, query: string, filters: SearchFilters, scope: SearchScope): Promise<void> {
  const q = query.trim();
  if (!hasCriteria(q, filters)) return selectUnified(s, "all");
  s.unified = true;
  s.unifiedView = "search";
  s.allSearch = { query: q, filters: { ...filters }, scope };
  s.current = null;
  resetList(s);
  s.searchActive = true;
  s.searchQuery = q;
  await loadList(s);
}

export async function selectUnified(s: MailStore, view: UnifiedView = "all"): Promise<void> {
  if (view === "search") {
    const again = s.allSearch;
    if (again) return searchAll(s, again.query, again.filters, again.scope);
    view = "all";
  }
  s.allSearch = null;
  s.unified = true;
  s.unifiedView = view;
  s.current = null;
  s.searchActive = false;
  s.searchQuery = "";
  resetList(s);
  for (const account of s.accounts) void s.refreshStatus(account.id);
  await loadList(s, true);
}

export async function selectFolder(s: MailStore, accountId: string, folder: string) {
  s.unified = false;
  s.current = { accountId, folder };
  s.searchActive = false;
  s.searchQuery = "";
  resetList(s);
  await loadList(s, true);
}

/** Whether cached rows may replace an empty list: the server has not answered, or it failed first. */
function cacheMayShow(s: MailStore, token: number) {
  return token === s.listToken && !s.messages.length && (s.listLoading || s.listError !== null);
}

function adoptCached(s: MailStore, rows: ListRow[]) {
  replaceRows(s, rows);
  s.total = rows.length;
  s.page = 0;
  if (s.listError !== null) {
    // The server failed before the cache arrived: keep the rows and show the error with them.
    s.syncError = s.listError;
    s.listError = null;
  }
}

/** Shows a folder's locally cached headers while the server answers (or after it failed first). */
async function showCachedFolder(s: MailStore, token: number, accountId: string, folder: string) {
  try {
    const rows = indexRows(await api.cachedMessages(accountId, folder), accountId, folder);
    if (!rows.length || !cacheMayShow(s, token)) return;
    adoptCached(s, rows.slice(0, PAGE_SIZE).sort(byNewest));
  } catch {
    /* the index is only a head start */
  }
}

/** Cached INBOX rows of the given accounts, filtered like the open unified view. */
async function cachedInboxes(accountIds: string[], view: UnifiedView): Promise<ListRow[]> {
  const lists = await Promise.all(
    accountIds.map((id) =>
      // Display rows name their account and folder (the list shows the account chip from them).
      api.cachedMessages(id, "INBOX").then(
        (page) => indexRows(page, id, "INBOX"),
        () => [] as ListRow[],
      ),
    ),
  );
  const rows = lists.flat();
  if (view === "unseen") return rows.filter((m) => !m.seen);
  if (view === "flagged") return rows.filter((m) => m.flagged);
  return rows;
}

async function showCachedUnified(s: MailStore, token: number) {
  const rows = await cachedInboxes(s.accounts.map((a) => a.id), s.unifiedView);
  if (!rows.length || !cacheMayShow(s, token)) return;
  adoptCached(s, rows.sort(byNewest).slice(0, PAGE_SIZE));
}

/** Fresh rows of another generation of a folder already shown: its UIDs changed meaning. */
function mixesGenerations(shown: ListRow[], fresh: ListRow[]): boolean {
  return fresh.some((f) => f.state === "live" && shown.some((m) => m.state === "live" && m.ref.accountId === f.ref.accountId && m.ref.folder === f.ref.folder && !sameFolder(m.ref, f.ref)));
}

async function loadUnified(s: MailStore, showCached = false, merge = false) {
  const token = ++s.listToken;
  s.listLoading = true;
  s.loadingMore = false;
  s.listError = null;
  s.syncError = null;
  const searching = s.unifiedView === "search" ? s.allSearch : null;
  if (showCached && !searching) void showCachedUnified(s, token);
  try {
    const view = s.unifiedView;
    // Search results are never mixed with cached headers: they only show what the server just matched.
    const page = searching
      ? await api.searchAll(searching.query, searching.filters, searching.scope)
      : view === "unseen" || view === "flagged"
        ? await api.searchUnified(view)
        : await api.listUnifiedInbox(null);
    if (token !== s.listToken) return;
    for (const message of page.messages) s.rememberRecipients(message.accountId, [message]);
    // An account that failed keeps its cached rows (display-only) instead of vanishing from the list.
    const failed = page.failures.map((f) => f.accountId);
    const stale = failed.length && !searching ? await cachedInboxes(failed, s.unifiedView) : [];
    if (token !== s.listToken) return;
    const rows = [...unifiedRows(page.messages), ...stale].sort(byNewest);
    // A folder whose UIDs changed meaning is never merged into its earlier generation's rows: replace and adopt the fresh cursor.
    const merged = merge && !stale.length && !page.failures.length && !mixesGenerations(s.messages, rows) ? mergeFirstPage(s.messages, rows, page.cursor === null) : null;
    replaceRows(s, merged ? merged.rows : rows);
    s.syncError = null;
    s.total = page.total;
    s.page = 0;
    s.unifiedCursor = merged?.kept ? s.unifiedCursor : page.cursor;
    s.unifiedFailures = page.failures;
  } catch (e) {
    if (token !== s.listToken) return;
    reportListError(s, e);
  } finally {
    if (token === s.listToken) s.listLoading = false;
  }
}

/** A failed refresh keeps the cached list on screen (offline); otherwise it shows the error state. */
function reportListError(s: MailStore, e: unknown) {
  if (s.displayOnly) s.syncError = userMessage(e);
  else s.listError = userMessage(e);
}

async function loadMoreUnified(s: MailStore) {
  const cursor = s.unifiedCursor;
  if (!cursor || s.loadingMore || s.listLoading) return;
  const token = s.listToken;
  s.loadingMore = true;
  try {
    const page = await api.listUnifiedInbox(cursor);
    if (token !== s.listToken) return;
    for (const message of page.messages) s.rememberRecipients(message.accountId, [message]);
    const fresh = unifiedRows(page.messages);
    // Rows of another generation of a folder already shown mean its UIDs changed meaning: reload instead of mixing them.
    if (mixesGenerations(s.messages, fresh)) {
      s.loadingMore = false;
      await loadList(s);
      return;
    }
    const known = new Map(s.messages.map((m) => [m.id, m]));
    // An account that recovered returns live rows for messages shown from the cache: swap them in place.
    const live = new Map(fresh.filter((m) => known.get(m.id)?.state === "display").map((m) => [m.id, m]));
    const added = fresh.filter((m) => !known.has(m.id));
    replaceRows(s, [...s.messages.map((m) => live.get(m.id) ?? m), ...added]);
    s.total = page.total;
    s.unifiedFailures = page.failures;
    // Guard against an endless loop if nothing new came back.
    s.unifiedCursor = added.length || live.size ? page.cursor : null;
  } catch (e) {
    if (token === s.listToken) toasts.error(tr(`Could not load more messages: ${userMessage(e)}`, `No se pudieron cargar más mensajes: ${userMessage(e)}`));
  } finally {
    if (token === s.listToken) s.loadingMore = false;
  }
}

/** `merge`: a background refresh that keeps the pages loaded after the first (see mergeFirstPage). */
export async function loadList(s: MailStore, showCached = false, merge = false) {
  if (s.unified) return loadUnified(s, showCached, merge);
  const loc = s.current;
  if (!loc) return;
  const token = ++s.listToken;
  s.listLoading = true;
  s.loadingMore = false;
  s.listError = null;
  s.syncError = null;
  if (showCached) void showCachedFolder(s, token, loc.accountId, loc.folder);
  try {
    const page = await api.listMessages(loc.accountId, loc.folder, 0, PAGE_SIZE);
    if (token !== s.listToken) return;
    s.syncError = null;
    // A new generation of the folder means the loaded pages are of another folder: never merged.
    const sameGeneration = s.listValidity === (page.uidValidity ?? null);
    s.listValidity = page.uidValidity ?? null;
    s.rememberRecipients(loc.accountId, page.messages);
    const fresh = folderRows(page.messages, { accountId: loc.accountId, folder: loc.folder, uidValidity: s.listValidity }).sort(byNewest);
    const merged = merge && sameGeneration ? mergeFirstPage(s.messages, fresh, page.messages.length < PAGE_SIZE) : null;
    replaceRows(s, merged ? merged.rows : fresh);
    s.total = page.total;
    s.page = merged?.kept ? s.page : 0;
    s.searchActive = false;
  } catch (e) {
    if (token !== s.listToken) return;
    reportListError(s, e);
  } finally {
    if (token === s.listToken) s.listLoading = false;
  }
}

export async function loadMore(s: MailStore) {
  if (s.unified) return loadMoreUnified(s);
  const loc = s.current;
  if (!loc || s.loadingMore || s.listLoading || !s.hasMore || s.displayOnly) return;
  const token = s.listToken;
  const next = s.page + 1;
  s.loadingMore = true;
  try {
    const page = await api.listMessages(loc.accountId, loc.folder, next, PAGE_SIZE);
    if (token !== s.listToken) return;
    // A page of another generation (or one that cannot be tied to the list's) is never appended: reload.
    const pageValidity = page.uidValidity ?? null;
    if ((s.listValidity !== null || pageValidity !== null) && s.listValidity !== pageValidity) {
      s.loadingMore = false;
      await loadList(s);
      return;
    }
    s.rememberRecipients(loc.accountId, page.messages);
    const known = new Set(s.messages.map((m) => m.id));
    const fresh = folderRows(page.messages, { accountId: loc.accountId, folder: loc.folder, uidValidity: pageValidity }).filter((m) => !known.has(m.id));
    replaceRows(s, [...s.messages, ...fresh.sort(byNewest)]);
    s.total = page.total;
    s.page = next;
    // Guard against an endless loop if the server returns nothing new.
    if (!page.messages.length) s.total = s.messages.length;
  } catch (e) {
    if (token === s.listToken) toasts.error(tr(`Could not load more messages: ${userMessage(e)}`, `No se pudieron cargar más mensajes: ${userMessage(e)}`));
  } finally {
    if (token === s.listToken) s.loadingMore = false;
  }
}

export async function refresh(s: MailStore) {
  if (s.searchActive && !s.unified) await search(s, s.searchQuery);
  else await loadList(s);
}

export async function search(s: MailStore, query: string) {
  const loc = s.current;
  const q = query.trim();
  if (!loc) return;
  if (!q) return clearSearch(s);
  const token = ++s.listToken;
  cancelGesture(s);
  s.searchQuery = q;
  s.searchActive = true;
  s.listLoading = true;
  s.listError = null;
  s.syncError = null;
  try {
    const page = await api.searchMessages(loc.accountId, loc.folder, q);
    if (token !== s.listToken) return;
    // A page without a generation is unbound: its rows are display-only, so actions sync the list first.
    s.listValidity = page.uidValidity ?? null;
    s.rememberRecipients(loc.accountId, page.messages);
    replaceRows(s, folderRows(page.messages, { accountId: loc.accountId, folder: loc.folder, uidValidity: s.listValidity }).sort(byNewest));
    s.total = page.total;
  } catch (e) {
    if (token !== s.listToken) return;
    s.listError = userMessage(e);
    replaceRows(s, []);
  } finally {
    if (token === s.listToken) s.listLoading = false;
  }
}

export async function clearSearch(s: MailStore) {
  if (s.unified && s.unifiedView === "search") return selectUnified(s, "all");
  if (!s.searchActive) {
    s.searchQuery = "";
    return;
  }
  s.searchActive = false;
  s.searchQuery = "";
  await loadList(s);
}
