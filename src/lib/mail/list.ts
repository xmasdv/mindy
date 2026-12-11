// The message list: folder pages, search, the unified views, the header-index (cached) head start,
// and the single place a list is replaced (`replaceRows`), which reconciles every piece of state
// that points at rows.
import { api, PAGE_SIZE } from "../api";
import { userMessage } from "../errors";
import { hasCriteria } from "../search-all";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { sameFolder, type CachedPage, type MessageSummary, type SearchFilters, type SearchScope } from "../types";
import type { MailStore, UnifiedView } from "../store.svelte";
import { cancelGesture, checkGesture } from "./drag";
import { byNewest, ingest, isActionable, reconcile, rowKey } from "./rows";

/**
 * Replaces the list on screen. EVERY replacement goes through here: selection, anchor, cursor,
 * the open message, the context menu, the drag gesture and the pending delete prompt survive
 * only when their row (same ref) is still in the new list; anything else is dropped.
 */
export function replaceRows(s: MailStore, next: MessageSummary[]) {
  const kept = reconcile(s.messages, next);
  s.listRevision++;
  s.messages = next;
  s.selectedRows = s.selectedRows.filter((key) => kept.has(key));
  if (s.selectionAnchor !== null && !kept.has(s.selectionAnchor)) s.selectionAnchor = null;
  if (s.cursorKey !== null && !kept.has(s.cursorKey)) s.cursorKey = null;
  // A message that is only a header-index row now (its account failed) must not stay readable.
  if (s.openKey !== null && !(kept.has(s.openKey) && isActionable(s.find(s.openKey)))) s.closeReader();
  if (s.menu && !s.menu.rows.every((key) => kept.has(key))) s.menu = null;
  if (s.pending && !s.pending.groups.every((g) => g.keys.every((key) => kept.has(key)))) s.pending = null;
  checkGesture(s, kept);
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

/** Cached rows as display-only list rows (the index keeps no recipients or size). */
function cachedRows(page: CachedPage | null, accountId: string, folder: string): MessageSummary[] {
  const rows = (page?.messages ?? []).map((r): MessageSummary => ({ to: [], size: 0, ...r, cached: true }));
  return ingest(rows, { accountId, folder, uidValidity: page?.uidValidity ?? null });
}

/** Whether cached rows may replace an empty list: the server has not answered, or it failed first. */
function cacheMayShow(s: MailStore, token: number) {
  return token === s.listToken && !s.messages.length && (s.listLoading || s.listError !== null);
}

function adoptCached(s: MailStore, rows: MessageSummary[]) {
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
    const rows = cachedRows(await api.cachedMessages(accountId, folder), accountId, folder);
    if (!rows.length || !cacheMayShow(s, token)) return;
    adoptCached(s, rows.slice(0, PAGE_SIZE).sort(byNewest));
  } catch {
    /* the index is only a head start */
  }
}

/** Cached INBOX rows of the given accounts, filtered like the open unified view. */
async function cachedInboxes(accountIds: string[], view: UnifiedView): Promise<MessageSummary[]> {
  const lists = await Promise.all(
    accountIds.map((id) =>
      api.cachedMessages(id, "INBOX").then(
        // Unified rows name their account and folder (the list shows the account chip from them).
        (page) => cachedRows(page, id, "INBOX").map((m) => ({ ...m, accountId: id, folder: "INBOX" })),
        () => [] as MessageSummary[],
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

async function loadUnified(s: MailStore, showCached = false) {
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
    for (const message of page.messages) if (message.accountId) s.rememberRecipients(message.accountId, [message]);
    // An account that failed keeps its cached rows (display-only) instead of vanishing from the list.
    const failed = page.failures.map((f) => f.accountId);
    const stale = failed.length && !searching ? await cachedInboxes(failed, s.unifiedView) : [];
    if (token !== s.listToken) return;
    replaceRows(s, ingest([...page.messages, ...stale]).sort(byNewest));
    s.syncError = null;
    s.total = page.total;
    s.page = 0;
    s.unifiedCursor = page.cursor;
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
    for (const message of page.messages) if (message.accountId) s.rememberRecipients(message.accountId, [message]);
    const fresh = ingest(page.messages);
    // Rows of another generation of a folder already shown mean its UIDs changed meaning: reload instead of mixing them.
    const mixed = fresh.some((f) => f.ref && s.messages.some((m) => !m.cached && m.ref && f.ref && m.ref.accountId === f.ref.accountId && m.ref.folder === f.ref.folder && !sameFolder(m.ref, f.ref)));
    if (mixed) {
      s.loadingMore = false;
      await loadList(s);
      return;
    }
    const known = new Map(s.messages.map((m) => [rowKey(m), m]));
    // An account that recovered returns live rows for messages shown from the cache: swap them in place.
    const live = new Map(fresh.filter((m) => known.get(rowKey(m))?.cached).map((m) => [rowKey(m), m]));
    const added = fresh.filter((m) => !known.has(rowKey(m)));
    replaceRows(s, [...s.messages.map((m) => live.get(rowKey(m)) ?? m), ...added]);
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

export async function loadList(s: MailStore, showCached = false) {
  if (s.unified) return loadUnified(s, showCached);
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
    s.listValidity = page.uidValidity ?? null;
    s.rememberRecipients(loc.accountId, page.messages);
    replaceRows(s, ingest(page.messages, { accountId: loc.accountId, folder: loc.folder, uidValidity: s.listValidity }).sort(byNewest));
    s.total = page.total;
    s.page = 0;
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
    const known = new Set(s.messages.map(rowKey));
    const fresh = ingest(page.messages, { accountId: loc.accountId, folder: loc.folder, uidValidity: pageValidity }).filter((m) => !known.has(rowKey(m)));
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
    // A page without a generation is unbound: its rows have no ref, so actions refuse them and ask for a refresh.
    s.listValidity = page.uidValidity ?? null;
    s.rememberRecipients(loc.accountId, page.messages);
    replaceRows(s, ingest(page.messages, { accountId: loc.accountId, folder: loc.folder, uidValidity: s.listValidity }).sort(byNewest));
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
