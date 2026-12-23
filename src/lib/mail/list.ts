// The message list: folder pages, search, the unified views, the header-index (cached) head start,
// and the single place a list is replaced (`replaceRows`), which reconciles every piece of state
// that points at rows.
import { SvelteMap } from "svelte/reactivity";
import { api, PAGE_SIZE } from "../api";
import { errorDetail, errorKind, errorRetryAfter, userMessage, type AppErrorKind } from "../errors";
import { hasCriteria } from "../search-all";
import { t } from "#lib/i18n";
import { toasts } from "../toast.svelte";
import { sameFolder, type FolderRef, type ListRow, type SearchFilters, type SearchScope, type UnifiedCursor, type UnifiedFailure } from "../types";
import type { AccountsStore } from "../stores/accounts.svelte";
import type { ListStore, UnifiedAccountState, UnifiedView } from "../stores/list.svelte";
import type { PrefsStore } from "../stores/prefs.svelte";
import type { ReaderStore } from "../stores/reader.svelte";
import type { SelectionStore } from "../stores/selection.svelte";
import type { UiStore } from "../stores/ui.svelte";
import { conversationToListRow } from "./conversations";
import { cancelGesture, checkGesture } from "./drag";
import { byNewest, folderRows, indexRows, isActionable, reconcile, rowAccountId, rowRef, unifiedRows } from "./rows";
import type { Addressed } from "./accounts";

/** What the list flow reads and writes: the list, its selection, the open message, and the rows' accounts. */
export interface ListContext {
  readonly accounts: AccountsStore;
  readonly list: ListStore;
  readonly prefs?: PrefsStore;
  readonly reader: ReaderStore;
  readonly selection: SelectionStore;
  readonly ui: UiStore;
  refreshStatus(accountId: string, paths?: string[]): Promise<void>;
  rememberRecipients(accountId: string, messages: Addressed[]): void;
}

/**
 * Replaces the list on screen. EVERY replacement goes through here: selection, anchor, cursor,
 * the open message, the context menu, the drag gesture and the pending delete prompt survive
 * only when their row (same ref) is still in the new list; anything else is dropped.
 */
export function replaceRows(s: ListContext, next: ListRow[], bumpRevision = true) {
  const kept = reconcile(s.list.messages, next);
  s.list.replace(next, bumpRevision);
  s.selection.retain((id) => kept.has(id));
  if (s.selection.selectionAnchor !== null && !kept.has(s.selection.selectionAnchor)) s.selection.selectionAnchor = null;
  if (s.selection.cursorKey !== null && !kept.has(s.selection.cursorKey)) s.selection.cursorKey = null;
  if (s.selection.keptOpenKey !== null && !kept.has(s.selection.keptOpenKey)) s.selection.keptOpenKey = null;
  // An unbound row (without a generation) must not stay readable.
  if (s.reader.openKey !== null && !(kept.has(s.reader.openKey) && rowRef(s.list.find(s.reader.openKey)) !== null)) {
    s.selection.keptOpenKey = null;
    s.reader.close();
  }
  s.ui.dropMissingRows(kept);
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
  // If the fresh first page shares no row with the old list, an unknown number of messages may sit between them.
  if (kept.length > 0 && !old.some((m) => ids.has(m.id))) return null;
  return { rows: [...fresh, ...kept].sort(byNewest), kept: kept.length };
}

/** Recomputes each account's offset after a merged unified refresh so Load more neither skips nor duplicates rows. */
function mergedUnifiedCursor(
  prev: UnifiedCursor | null,
  fresh: UnifiedCursor | null,
  rows: ListRow[],
): UnifiedCursor | null {
  if (prev === null || typeof prev !== "object") return prev;
  const counts = new Map<string, number>();
  for (const row of rows) {
    const id = row.state === "live" ? row.ref.accountId : row.accountId;
    counts.set(id, (counts.get(id) ?? 0) + 1);
  }
  const next: UnifiedCursor = {};
  const ids = new Set([...Object.keys(prev), ...(fresh && typeof fresh === "object" ? Object.keys(fresh) : [])]);
  for (const id of ids) next[id] = counts.get(id) ?? 0;
  return next;
}

export interface ListErrorMeta {
  kind: AppErrorKind;
  retryAfter?: number;
}

const listErrorMeta = new SvelteMap<ListStore, ListErrorMeta>();

/** Typed error metadata (kind and retryAfter) for the current listError or syncError, when known. */
export function getListErrorMeta(list: ListStore): ListErrorMeta | null {
  return listErrorMeta.get(list) ?? null;
}

function setListErrorMeta(list: ListStore, e: unknown) {
  const kind = errorKind(e);
  const retryAfter = errorRetryAfter(e);
  listErrorMeta.set(list, retryAfter !== undefined ? { kind, retryAfter } : { kind });
}

function clearListErrorMeta(list: ListStore) {
  listErrorMeta.delete(list);
}

export function resetList(s: ListContext) {
  s.list.navigate();
  s.selection.quickFilter = "all";
  s.selection.keptOpenKey = null;
  cancelGesture(s);
  s.reader.close();
  replaceRows(s, []);
  s.list.total = 0;
  s.list.page = 0;
  s.list.listError = null;
  s.list.listLoading = false;
  s.list.loadingMore = false;
  s.list.syncError = null;
  clearListErrorMeta(s.list);
  s.list.listValidity = null;
  s.list.unifiedCursor = null;
  s.list.conversationCursor = null;
  s.list.conversationMode = false;
  s.list.unifiedAccounts.clear();
  s.list.accountRevisions.clear();
  s.list.accountSeq.clear();
  s.list.unifiedFailures = [];
  s.list.searchMatches = null;
  s.list.searchComplete = null;
}

/** Searches every account at once and shows the hits as the virtual "Search results" view. */
export async function searchAll(s: ListContext, query: string, filters: SearchFilters, scope: SearchScope): Promise<void> {
  const q = query.trim();
  if (!hasCriteria(q, filters)) return selectUnified(s, "all");
  s.list.unified = true;
  s.list.unifiedView = "search";
  s.list.allSearch = { query: q, filters: { ...filters }, scope };
  s.list.current = null;
  resetList(s);
  s.list.searchActive = true;
  s.list.searchQuery = q;
  await loadList(s);
}

export async function selectUnified(s: ListContext, view: UnifiedView = "all"): Promise<void> {
  if (view === "search") {
    const again = s.list.allSearch;
    if (again) return searchAll(s, again.query, again.filters, again.scope);
    view = "all";
  }
  s.list.allSearch = null;
  s.list.unified = true;
  s.list.unifiedView = view;
  s.list.current = null;
  s.list.searchActive = false;
  s.list.searchQuery = "";
  resetList(s);
  for (const account of s.accounts.items) void s.refreshStatus(account.id);
  await loadList(s, true);
}

export async function selectFolder(s: ListContext, accountId: string, folder: string) {
  s.list.unified = false;
  s.list.current = { accountId, folder };
  s.list.searchActive = false;
  s.list.searchQuery = "";
  resetList(s);
  await loadList(s, true);
  if (
    folder.toUpperCase() !== "INBOX" &&
    !s.list.unified &&
    s.list.current?.accountId === accountId &&
    s.list.current.folder === folder
  ) {
    void s.refreshStatus(accountId, [folder]);
  }
}

/** Whether cached rows may replace an empty list: the server has not answered, or it failed first. */
function cacheMayShow(s: ListContext, token: number) {
  return token === s.list.listToken && !s.list.messages.length && (s.list.listLoading || s.list.listError !== null);
}

function adoptCached(s: ListContext, rows: ListRow[]) {
  replaceRows(s, rows);
  s.list.total = rows.length;
  s.list.page = 0;
  if (s.list.listError !== null) {
    // The server failed before the cache arrived: keep the rows and show the error with them.
    s.list.syncError = s.list.listError;
    s.list.listError = null;
  }
}

/** Shows a folder's locally cached headers while the server answers (or after it failed first). */
async function showCachedFolder(s: ListContext, token: number, accountId: string, folder: string) {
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
        (page) => {
          const r = indexRows(page, id, "INBOX");
          return view === "all" ? r.sort(byNewest).slice(0, PAGE_SIZE) : r;
        },
        () => [] as ListRow[],
      ),
    ),
  );
  const rows = lists.flat();
  if (view === "unseen") return rows.filter((m) => !m.seen);
  if (view === "flagged") return rows.filter((m) => m.flagged);
  return rows;
}

async function showCachedUnified(s: ListContext, token: number) {
  const allIds = s.accounts.items.map((a) => a.id);
  const targetIds =
    s.list.unifiedView === "all" && s.list.unifiedAccounts.size > 0
      ? allIds.filter((id) => s.list.unifiedAccounts.get(id)?.status === "pending")
      : allIds;
  if (!targetIds.length) return;
  const rows = await cachedInboxes(targetIds, s.list.unifiedView);
  if (!rows.length || token !== s.list.listToken || (!s.list.listLoading && s.list.listError === null)) return;
  if (s.list.unifiedView === "all" && s.list.unifiedAccounts.size > 0) {
    // Fast accounts may have already settled live (even with 0 rows); only fill cached rows for still-pending accounts.
    const pendingIds = new Set(targetIds.filter((id) => s.list.unifiedAccounts.get(id)?.status === "pending"));
    const presentIds = new Set(s.list.messages.map(rowAccountId));
    const toAdd = rows.filter((r) => {
      const id = rowAccountId(r);
      return pendingIds.has(id) && !presentIds.has(id);
    });
    if (toAdd.length) replaceRows(s, [...s.list.messages, ...toAdd].sort(byNewest), false);
    return;
  }
  if (!s.list.messages.length) {
    adoptCached(s, rows.sort(byNewest).slice(0, PAGE_SIZE));
  }
}

/** Fresh rows of another generation of a folder already shown: its UIDs changed meaning. */
function mixesGenerations(shown: ListRow[], fresh: ListRow[]): boolean {
  return fresh.some((f) => f.state === "live" && shown.some((m) => m.state === "live" && m.ref.accountId === f.ref.accountId && m.ref.folder === f.ref.folder && !sameFolder(m.ref, f.ref)));
}

function toUnifiedFailure(accountId: string, e: unknown): UnifiedFailure {
  const kind = errorKind(e);
  const backendKind: UnifiedFailure["kind"] = kind === "unknown" || kind === "update_failed" ? "network" : kind;
  const detail = errorDetail(e);
  const retryAfter = errorRetryAfter(e);
  return {
    accountId,
    error: userMessage(e),
    kind: backendKind,
    ...(detail !== undefined ? { detail } : {}),
    ...(retryAfter !== undefined ? { retryAfter } : {}),
  };
}

function upsertUnifiedFailure(s: ListContext, failure: UnifiedFailure) {
  s.list.unifiedFailures = [...s.list.unifiedFailures.filter((f) => f.accountId !== failure.accountId), failure];
}

function clearUnifiedFailure(s: ListContext, accountId: string) {
  if (s.list.unifiedFailures.some((f) => f.accountId === accountId)) {
    s.list.unifiedFailures = s.list.unifiedFailures.filter((f) => f.accountId !== accountId);
  }
}

function unifiedAccountIds(s: ListContext): string[] {
  if (s.accounts.items.length > 0) return s.accounts.items.map((a) => a.id);
  const fromRows = s.list.messages.map(rowAccountId);
  const fromCursor = s.list.unifiedCursor && typeof s.list.unifiedCursor === "object" ? Object.keys(s.list.unifiedCursor) : [];
  return [...new Set([...fromRows, ...fromCursor])];
}

function canLoadMoreAccount(state: UnifiedAccountState): boolean {
  return state.status === "failed" || (state.status === "live" && !state.exhausted);
}

function syncUnifiedTotalsAndCursor(s: ListContext) {
  let hasLive = false;
  let total = 0;
  let anyMore = false;
  for (const state of s.list.unifiedAccounts.values()) {
    if (state.status === "live") {
      hasLive = true;
      total += state.total ?? 0;
    }
    if (canLoadMoreAccount(state)) anyMore = true;
  }
  if (hasLive) s.list.total = total;
  else if (![...s.list.unifiedAccounts.values()].some((st) => st.status === "pending")) s.list.total = 0;

  if (!anyMore) {
    s.list.unifiedCursor = null;
    return;
  }
  const counts: UnifiedCursor = {};
  for (const id of s.list.unifiedAccounts.keys()) counts[id] = 0;
  for (const row of s.list.messages) {
    const id = rowAccountId(row);
    counts[id] = (counts[id] ?? 0) + 1;
  }
  s.list.unifiedCursor = counts;
}

function mergeAccountRows(
  s: ListContext,
  accountId: string,
  fresh: ListRow[],
  complete: boolean,
  merge: boolean,
  bumpRevision: boolean,
): number {
  const existing = s.list.messages.filter((m) => rowAccountId(m) === accountId);
  const others = s.list.messages.filter((m) => rowAccountId(m) !== accountId);
  const sameGeneration = !mixesGenerations(existing, fresh);
  const merged = merge && sameGeneration && existing.length > 0 && existing.every(isActionable)
    ? mergeFirstPage(existing, fresh, complete)
    : null;
  const accountRows = merged ? merged.rows : fresh;
  replaceRows(s, [...others, ...accountRows].sort(byNewest), bumpRevision);
  return accountRows.length;
}

function filterPendingDeletes(s: ListContext, incoming: ListRow[]): { rows: ListRow[]; hidden: number } {
  if (!s.list.pendingDeletes.size) return { rows: incoming, hidden: 0 };
  const kept: ListRow[] = [];
  let hidden = 0;
  for (const row of incoming) {
    if (s.list.pendingDeletes.has(row.id)) {
      s.list.pendingDeletes.set(row.id, row);
      hidden++;
    } else {
      kept.push(row);
    }
  }
  return { rows: kept, hidden };
}

async function applyAccountPage0(s: ListContext, token: number, accountId: string, merge: boolean) {
  const seq = s.list.nextAccountSeq(accountId);
  try {
    const page = await api.listMessages(accountId, "INBOX", 0, PAGE_SIZE);
    if (token !== s.list.listToken || seq !== s.list.accountSeq.get(accountId)) return;
    s.rememberRecipients(accountId, page.messages);
    const uidValidity = page.uidValidity ?? null;
    const allFresh = folderRows(page.messages, { accountId, folder: "INBOX", uidValidity }).sort(byNewest);
    const { rows: fresh, hidden: hiddenCount } = filterPendingDeletes(s, allFresh);
    const pageTotal = Math.max(0, page.total - hiddenCount);
    const complete = pageTotal <= fresh.length;
    const accountRowCount = mergeAccountRows(s, accountId, fresh, complete, merge, false);
    s.list.bumpAccountRevision(accountId);
    const exhausted =
      page.messages.length === 0 ||
      (page.messages.length < PAGE_SIZE && pageTotal <= fresh.length) ||
      (merge ? page.messages.length >= PAGE_SIZE && accountRowCount >= pageTotal : accountRowCount >= pageTotal);
    const nextPage = merge ? Math.max(Math.floor(accountRowCount / PAGE_SIZE), 1) : 1;
    s.list.unifiedAccounts.set(accountId, {
      status: "live",
      nextPage,
      total: pageTotal,
      exhausted,
    });
    clearUnifiedFailure(s, accountId);
    s.list.syncError = null;
    clearListErrorMeta(s.list);
    s.list.page = 0;
    syncUnifiedTotalsAndCursor(s);
  } catch (e) {
    if (token !== s.list.listToken || seq !== s.list.accountSeq.get(accountId)) return;
    const stale = await cachedInboxes([accountId], "all");
    if (token !== s.list.listToken || seq !== s.list.accountSeq.get(accountId)) return;
    const hasCachedOnScreen = s.list.messages.some((m) => rowAccountId(m) === accountId && m.state === "display");
    const hasLiveOnScreen = s.list.messages.some((m) => rowAccountId(m) === accountId && m.state === "live");
    if (!hasCachedOnScreen && (stale.length > 0 || !hasLiveOnScreen)) {
      const others = s.list.messages.filter((m) => rowAccountId(m) !== accountId);
      replaceRows(s, [...others, ...stale].sort(byNewest), false);
      s.list.bumpAccountRevision(accountId);
    }
    s.list.unifiedAccounts.set(accountId, {
      status: "failed",
      nextPage: 0,
      total: null,
      exhausted: false,
    });
    upsertUnifiedFailure(s, toUnifiedFailure(accountId, e));
    syncUnifiedTotalsAndCursor(s);
  }
}

async function loadUnifiedAll(s: ListContext, token: number, showCached: boolean, merge: boolean) {
  const accountIds = unifiedAccountIds(s);
  s.list.unifiedAccounts.clear();
  s.list.unifiedFailures = [];
  if (accountIds.length === 0) {
    replaceRows(s, []);
    s.list.total = 0;
    s.list.page = 0;
    s.list.unifiedCursor = null;
    s.list.listLoading = false;
    return;
  }
  for (const id of accountIds) {
    s.list.unifiedAccounts.set(id, {
      status: "pending",
      nextPage: 0,
      total: null,
      exhausted: false,
    });
  }
  if (showCached) void showCachedUnified(s, token);
  try {
    await Promise.all(accountIds.map((id) => applyAccountPage0(s, token, id, merge)));
  } finally {
    if (token === s.list.listToken) s.list.listLoading = false;
  }
}

export async function refreshUnifiedAccount(s: ListContext, accountId: string) {
  if (!s.list.unified || s.list.unifiedView !== "all" || s.list.searchActive) return;
  const token = s.list.listToken;
  await applyAccountPage0(s, token, accountId, true);
}

async function loadUnified(s: ListContext, showCached = false, merge = false) {
  const token = s.list.startLoad();
  s.list.listLoading = true;
  s.list.loadingMore = false;
  s.list.listError = null;
  s.list.syncError = null;
  clearListErrorMeta(s.list);
  const view = s.list.unifiedView;
  const searching = view === "search" ? s.list.allSearch : null;
  if (!searching && view === "all") {
    return loadUnifiedAll(s, token, showCached, merge);
  }
  if (showCached && !searching) void showCachedUnified(s, token);
  try {
    // Search results are never mixed with cached headers: they only show what the server just matched.
    const page = searching
      ? await api.searchAll(searching.query, searching.filters, searching.scope)
      : await api.searchUnified(view === "flagged" ? "flagged" : "unseen");
    if (token !== s.list.listToken) return;
    for (const message of page.messages) s.rememberRecipients(message.accountId, [message]);
    // An account that failed keeps its cached rows (display-only) instead of vanishing from the list.
    const failed = page.failures.map((f) => f.accountId);
    const stale = failed.length && !searching ? await cachedInboxes(failed, s.list.unifiedView) : [];
    if (token !== s.list.listToken) return;
    const rows = [...unifiedRows(page.messages), ...stale].sort(byNewest);
    // A folder whose UIDs changed meaning is never merged into its earlier generation's rows: replace and adopt the fresh cursor.
    const merged = merge && !stale.length && !page.failures.length && !mixesGenerations(s.list.messages, rows) ? mergeFirstPage(s.list.messages, rows, page.cursor === null) : null;
    replaceRows(s, merged ? merged.rows : rows);
    s.list.syncError = null;
    s.list.total = page.total;
    s.list.page = 0;
    s.list.unifiedCursor = merged?.kept ? mergedUnifiedCursor(s.list.unifiedCursor, page.cursor, merged.rows) : page.cursor;
    s.list.unifiedFailures = page.failures;
    s.list.searchMatches = page.matches ?? null;
    s.list.searchComplete = page.complete ?? null;
  } catch (e) {
    if (token !== s.list.listToken) return;
    reportListError(s, e);
  } finally {
    if (token === s.list.listToken) s.list.listLoading = false;
  }
}

/** A failed refresh keeps already-loaded rows (cached or live) on screen; otherwise it shows the error state. */
function reportListError(s: ListContext, e: unknown) {
  setListErrorMeta(s.list, e);
  if (s.list.displayOnly || s.list.messages.length > 0) s.list.syncError = userMessage(e);
  else s.list.listError = userMessage(e);
}

async function loadMoreUnifiedAll(s: ListContext, token: number) {
  if (s.list.unifiedAccounts.size === 0 && s.list.unifiedCursor && typeof s.list.unifiedCursor === "object") {
    for (const [id, offset] of Object.entries(s.list.unifiedCursor)) {
      s.list.unifiedAccounts.set(id, {
        status: "live",
        nextPage: Math.max(1, Math.floor(offset / PAGE_SIZE)),
        total: null,
        exhausted: false,
      });
    }
  }

  const toFetch: { accountId: string; page: number; wasFailed: boolean }[] = [];
  for (const [accountId, state] of s.list.unifiedAccounts) {
    if (state.status === "failed" || (state.status === "live" && !state.exhausted)) {
      toFetch.push({ accountId, page: state.nextPage, wasFailed: state.status === "failed" });
    }
  }

  const results = await Promise.all(
    toFetch.map(async ({ accountId, page, wasFailed }) => {
      try {
        const res = await api.listMessages(accountId, "INBOX", page, PAGE_SIZE);
        return { ok: true as const, accountId, page, wasFailed, res };
      } catch (error) {
        return { ok: false as const, accountId, page, error };
      }
    }),
  );
  if (token !== s.list.listToken) return;

  const freshRows: ListRow[] = [];
  const recoveredIds = new Set<string>();
  let firstError: unknown = null;

  for (const r of results) {
    if (!r.ok) {
      if (firstError === null) firstError = r.error;
      s.list.unifiedAccounts.set(r.accountId, {
        status: "failed",
        nextPage: r.page,
        total: s.list.unifiedAccounts.get(r.accountId)?.total ?? null,
        exhausted: false,
      });
      upsertUnifiedFailure(s, toUnifiedFailure(r.accountId, r.error));
      continue;
    }
    s.rememberRecipients(r.accountId, r.res.messages);
    const uidValidity = r.res.uidValidity ?? null;
    const rows = folderRows(r.res.messages, { accountId: r.accountId, folder: "INBOX", uidValidity });
    if (mixesGenerations(s.list.messages, rows)) {
      s.list.loadingMore = false;
      await loadList(s);
      return;
    }
    freshRows.push(...rows);
    if (r.wasFailed) recoveredIds.add(r.accountId);
    const fetchedThrough = r.page * PAGE_SIZE + r.res.messages.length;
    const exhausted = r.res.messages.length === 0 || (r.res.messages.length < PAGE_SIZE && r.res.total <= fetchedThrough) || fetchedThrough >= r.res.total;
    s.list.unifiedAccounts.set(r.accountId, {
      status: "live",
      nextPage: r.page + 1,
      total: r.res.total,
      exhausted,
    });
    clearUnifiedFailure(s, r.accountId);
  }

  const known = new Map(s.list.messages.map((m) => [m.id, m]));
  const live = new Map(freshRows.filter((m) => known.get(m.id)?.state === "display").map((m) => [m.id, m]));
  const added = freshRows.filter((m) => !known.has(m.id));
  const keptBase = s.list.messages
    .filter((m) => !(m.state === "display" && recoveredIds.has(rowAccountId(m)) && !live.has(m.id)))
    .map((m) => live.get(m.id) ?? m);
  replaceRows(s, [...keptBase, ...added].sort(byNewest));
  syncUnifiedTotalsAndCursor(s);

  if (added.length === 0 && live.size === 0) {
    if (firstError !== null && results.every((r) => !r.ok)) {
      toasts.error(t("mail.list.loadMoreFailed", { reason: userMessage(firstError) }));
    } else if (![...s.list.unifiedAccounts.values()].some(canLoadMoreAccount)) {
      s.list.unifiedCursor = null;
    }
  }
}

async function loadMoreUnified(s: ListContext) {
  const cursor = s.list.unifiedCursor;
  if (!cursor || s.list.loadingMore || s.list.listLoading) return;
  const token = s.list.listToken;
  s.list.loadingMore = true;
  try {
    if (s.list.unifiedView === "all") {
      await loadMoreUnifiedAll(s, token);
      return;
    }
    const page = await api.listUnifiedInbox(cursor);
    if (token !== s.list.listToken) return;
    for (const message of page.messages) s.rememberRecipients(message.accountId, [message]);
    const fresh = unifiedRows(page.messages);
    // Rows of another generation of a folder already shown mean its UIDs changed meaning: reload instead of mixing them.
    if (mixesGenerations(s.list.messages, fresh)) {
      s.list.loadingMore = false;
      await loadList(s);
      return;
    }
    const known = new Map(s.list.messages.map((m) => [m.id, m]));
    // An account that recovered returns live rows for messages shown from the cache: swap them in place.
    const live = new Map(fresh.filter((m) => known.get(m.id)?.state === "display").map((m) => [m.id, m]));
    const added = fresh.filter((m) => !known.has(m.id));
    replaceRows(s, [...s.list.messages.map((m) => live.get(m.id) ?? m), ...added]);
    s.list.total = page.total;
    s.list.unifiedFailures = page.failures;
    // Guard against an endless loop if nothing new came back.
    s.list.unifiedCursor = added.length || live.size ? page.cursor : null;
  } catch (e) {
    if (token === s.list.listToken) toasts.error(t("mail.list.loadMoreFailed", { reason: userMessage(e) }));
  } finally {
    if (token === s.list.listToken) s.list.loadingMore = false;
  }
}

/** `merge`: a background refresh that keeps the pages loaded after the first (see mergeFirstPage). */
export async function loadList(s: ListContext, showCached = false, merge = false) {
  if (s.list.unified) return loadUnified(s, showCached, merge);
  const loc = s.list.current;
  if (!loc) return;
  const token = s.list.startLoad();
  s.list.listLoading = true;
  s.list.loadingMore = false;
  s.list.listError = null;
  s.list.syncError = null;
  clearListErrorMeta(s.list);
  const useConversations = Boolean(s.prefs?.conversations) && !s.list.unified && !s.list.searchActive;
  if (showCached && !useConversations) void showCachedFolder(s, token, loc.accountId, loc.folder);
  try {
    if (useConversations) {
      const page = await api.listConversations(loc.accountId, loc.folder, null, PAGE_SIZE);
      if (token !== s.list.listToken) return;
      s.list.syncError = null;
      const firstMember = page.rows.find((r) => r.members.length > 0)?.members[0];
      const folder: FolderRef = {
        accountId: loc.accountId,
        folder: loc.folder,
        uidValidity: firstMember?.uidValidity ?? 0,
      };
      s.list.listValidity = firstMember?.uidValidity ?? null;
      s.rememberRecipients(
        loc.accountId,
        page.rows.map((r) => ({ from: r.latest.from, to: r.to ?? [] })),
      );
      const allFresh = page.rows.map((r) => conversationToListRow(r, folder));
      const { rows: fresh } = filterPendingDeletes(s, allFresh);
      replaceRows(s, fresh);
      s.list.conversationMode = true;
      s.list.conversationCursor = page.next;
      s.list.total = fresh.length + (page.next ? 1 : 0);
      s.list.page = 0;
      s.list.emptyPage = null;
      s.list.searchActive = false;
      s.list.searchMatches = null;
      s.list.searchComplete = null;
    } else {
      s.list.conversationMode = false;
      s.list.conversationCursor = null;
      const page = await api.listMessages(loc.accountId, loc.folder, 0, PAGE_SIZE);
      if (token !== s.list.listToken) return;
      s.list.syncError = null;
      // A new generation of the folder means the loaded pages are of another folder: never merged.
      const sameGeneration = s.list.listValidity === (page.uidValidity ?? null);
      s.list.listValidity = page.uidValidity ?? null;
      s.rememberRecipients(loc.accountId, page.messages);
      const allFresh = folderRows(page.messages, { accountId: loc.accountId, folder: loc.folder, uidValidity: s.list.listValidity }).sort(byNewest);
      const { rows: fresh, hidden: hiddenCount } = filterPendingDeletes(s, allFresh);
      const merged = merge && sameGeneration ? mergeFirstPage(s.list.messages, fresh, page.messages.length < PAGE_SIZE) : null;
      replaceRows(s, merged ? merged.rows : fresh);
      s.list.total = Math.max(0, page.total - hiddenCount);
      s.list.page = merged?.kept ? s.list.page : 0;
      s.list.emptyPage = null;
      s.list.searchActive = false;
      s.list.searchMatches = null;
      s.list.searchComplete = null;
    }
  } catch (e) {
    if (token !== s.list.listToken) return;
    reportListError(s, e);
  } finally {
    if (token === s.list.listToken) s.list.listLoading = false;
  }
}

export async function loadMore(s: ListContext) {
  if (s.list.unified) return loadMoreUnified(s);
  const loc = s.list.current;
  if (!loc || s.list.loadingMore || s.list.listLoading || !s.list.hasMore || s.list.displayOnly) return;
  const token = s.list.listToken;
  if (s.list.conversationMode) {
    const cursor = s.list.conversationCursor;
    if (!cursor) return;
    s.list.loadingMore = true;
    try {
      const page = await api.listConversations(loc.accountId, loc.folder, cursor, PAGE_SIZE);
      if (token !== s.list.listToken) return;
      const firstMember = page.rows.find((r) => r.members.length > 0)?.members[0];
      if (s.list.listValidity !== null && firstMember && s.list.listValidity !== firstMember.uidValidity) {
        s.list.loadingMore = false;
        await loadList(s);
        return;
      }
      const folder: FolderRef = {
        accountId: loc.accountId,
        folder: loc.folder,
        uidValidity: firstMember?.uidValidity ?? s.list.listValidity ?? 0,
      };
      s.rememberRecipients(
        loc.accountId,
        page.rows.map((r) => ({ from: r.latest.from, to: r.to ?? [] })),
      );
      const known = new Set(s.list.messages.map((m) => m.id));
      const fresh = page.rows.map((r) => conversationToListRow(r, folder)).filter((m) => !known.has(m.id));
      replaceRows(s, [...s.list.messages, ...fresh]);
      s.list.conversationCursor = fresh.length ? page.next : null;
      s.list.total = s.list.messages.length + (s.list.conversationCursor ? 1 : 0);
    } catch (e) {
      if (token === s.list.listToken) toasts.error(t("mail.list.loadMoreFailed", { reason: userMessage(e) }));
    } finally {
      if (token === s.list.listToken) s.list.loadingMore = false;
    }
    return;
  }
  // Derive the next page from loaded rows so merged arrivals/deletions never gap, advancing past all-overlap pages.
  const base = Math.floor(s.list.messages.length / PAGE_SIZE);
  const next = s.list.emptyPage !== null ? Math.max(base, s.list.emptyPage + 1) : base;
  s.list.loadingMore = true;
  try {
    const page = await api.listMessages(loc.accountId, loc.folder, next, PAGE_SIZE);
    if (token !== s.list.listToken) return;
    // A page of another generation (or one that cannot be tied to the list's) is never appended: reload.
    const pageValidity = page.uidValidity ?? null;
    if ((s.list.listValidity !== null || pageValidity !== null) && s.list.listValidity !== pageValidity) {
      s.list.loadingMore = false;
      await loadList(s);
      return;
    }
    s.rememberRecipients(loc.accountId, page.messages);
    const known = new Set(s.list.messages.map((m) => m.id));
    const fresh = folderRows(page.messages, { accountId: loc.accountId, folder: loc.folder, uidValidity: pageValidity }).filter((m) => !known.has(m.id));
    replaceRows(s, [...s.list.messages, ...fresh.sort(byNewest)]);
    s.list.total = page.total;
    s.list.page = next;
    // Guard against an endless loop if the server returns nothing new.
    if (!page.messages.length) {
      s.list.total = s.list.messages.length;
      s.list.emptyPage = null;
    } else {
      s.list.emptyPage = fresh.length ? null : next;
    }
  } catch (e) {
    if (token === s.list.listToken) toasts.error(t("mail.list.loadMoreFailed", { reason: userMessage(e) }));
  } finally {
    if (token === s.list.listToken) s.list.loadingMore = false;
  }
}

export async function refresh(s: ListContext) {
  if (s.list.searchActive && !s.list.unified) await search(s, s.list.searchQuery);
  else await loadList(s);
}

export async function search(s: ListContext, query: string) {
  const loc = s.list.current;
  const q = query.trim();
  if (!loc) return;
  if (!q) return clearSearch(s);
  const token = s.list.startLoad();
  cancelGesture(s);
  s.selection.keptOpenKey = null;
  s.list.searchQuery = q;
  s.list.searchActive = true;
  s.list.conversationMode = false;
  s.list.conversationCursor = null;
  s.list.listLoading = true;
  s.list.listError = null;
  s.list.syncError = null;
  clearListErrorMeta(s.list);
  try {
    const page = await api.searchMessages(loc.accountId, loc.folder, q);
    if (token !== s.list.listToken) return;
    // A page without a generation is unbound: its rows are display-only, so actions sync the list first.
    s.list.listValidity = page.uidValidity ?? null;
    s.rememberRecipients(loc.accountId, page.messages);
    replaceRows(s, folderRows(page.messages, { accountId: loc.accountId, folder: loc.folder, uidValidity: s.list.listValidity }).sort(byNewest));
    s.list.total = page.total;
    s.list.searchMatches = page.matches ?? null;
    s.list.searchComplete = page.complete ?? null;
  } catch (e) {
    if (token !== s.list.listToken) return;
    setListErrorMeta(s.list, e);
    s.list.listError = userMessage(e);
    s.list.searchMatches = null;
    s.list.searchComplete = null;
    replaceRows(s, []);
  } finally {
    if (token === s.list.listToken) s.list.listLoading = false;
  }
}

export async function clearSearch(s: ListContext) {
  if (s.list.unified && s.list.unifiedView === "search") return selectUnified(s, "all");
  if (!s.list.searchActive) {
    s.list.searchQuery = "";
    s.list.searchMatches = null;
    s.list.searchComplete = null;
    return;
  }
  s.list.searchActive = false;
  s.list.searchQuery = "";
  s.list.searchMatches = null;
  s.list.searchComplete = null;
  await loadList(s);
}
