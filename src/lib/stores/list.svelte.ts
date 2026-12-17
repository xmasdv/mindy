// The list on screen and where it comes from: the open folder or unified view, the rows, their paging
// and loading state, and the counters that keep a late answer from replacing the wrong list. The network
// and the flow that fills the list live in mail/list.ts; this store holds only the state and the reads
// and writes that touch nothing else.
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { indexMap } from "../selection";
import type { ConversationCursor, ListRow, SearchFilters, SearchScope, UnifiedCursor, UnifiedFailure } from "../types";
import type { Location } from "./ui.svelte";

export type UnifiedView = "all" | "unseen" | "flagged" | "search";

/** Per-account state for the progressive "All inboxes" unified load. */
export interface UnifiedAccountState {
  status: "pending" | "live" | "failed";
  nextPage: number;
  total: number | null;
  exhausted: boolean;
}

/** The running "search all accounts" (view "search"); kept so Refresh and Retry repeat it. */
export interface AllSearch {
  query: string;
  filters: SearchFilters;
  scope: SearchScope;
}

export class ListStore {
  /** The open folder (null in a unified view or before the first folder is opened). */
  current = $state<Location | null>(null);

  /** "All inboxes": the INBOX of every account merged newest first. */
  unified = $state(false);
  /** Which unified view is open: all inboxes, unread, or flagged (INBOX of every account), or a search. */
  unifiedView = $state<UnifiedView>("all");
  unifiedFailures = $state<UnifiedFailure[]>([]);
  allSearch = $state<AllSearch | null>(null);

  /** Rows carry `ref`; ids are row keys (interned refKeys). */
  messages = $state<ListRow[]>([]);
  /** Rows the server reports for the open folder or view (the "of N" count and the load-more check). */
  total = $state(0);
  /** Last page of a folder loaded through "load more" (0 = the first page only). */
  page = $state(0);
  listLoading = $state(false);
  loadingMore = $state(false);
  listError = $state<string | null>(null);
  /** Why the server list could not replace the cached rows on screen (shown with a Retry). */
  syncError = $state<string | null>(null);
  searchActive = $state(false);
  searchQuery = $state("");
  /** Server match count for the active search (a lower bound when `searchComplete` is false). */
  searchMatches = $state<number | null>(null);
  /** Whether the active search scanned the full scope (`false` when stopped at the window or scan cap). */
  searchComplete = $state<boolean | null>(null);

  /** UIDVALIDITY of the folder list on screen (a page of another one is never appended). Not reactive: only the flow reads it. */
  listValidity: number | null = null;
  /** Cursor of the next unified page (null when there is none). */
  unifiedCursor = $state<UnifiedCursor | null>(null);
  /** Cursor of the next conversation page (null when there is none). */
  conversationCursor = $state<ConversationCursor | null>(null);
  /** True while the active folder list is showing grouped conversations. */
  conversationMode = $state(false);
  /** Per-account pagination/settlement state for the progressive "All inboxes" view. */
  unifiedAccounts = new SvelteMap<string, UnifiedAccountState>();
  /** Per-account revision bumped on account-scoped unified replacements so unrelated accounts' rollbacks stay valid. */
  accountRevisions = new SvelteMap<string, number>();
  /** Per-account request sequence to ignore stale out-of-order responses for the same account. */
  accountSeq = new SvelteMap<string, number>();
  /** Accounts with a debounced background refresh pending (used for single-account unified refresh). */
  pendingRefreshAccounts = new SvelteSet<string>();
  /** Row keys currently being deleted -> suppressed live row if an in-flight listMessages resolved first (for rollback). */
  pendingDeletes = new SvelteMap<string, ListRow | null>();
  /** Last single-folder page that returned only already-loaded rows, so the next Load more advances past it. */
  emptyPage: number | null = null;
  /** Unsubscribes the mail-event listener (set once, on init). */
  unlistenMail: (() => void) | null = null;
  /** The pending debounced background refresh. */
  refreshTimer: ReturnType<typeof setTimeout> | undefined;

  /**
   * Bumped on every list replacement (`replace`), and nothing else. An optimistic action (a removal
   * waiting for the server) remembers it and rolls back only while it is unchanged: once the list was
   * replaced, the server's rows are the truth and the rollback must not write into them. It is not the
   * same as `listToken`: a load that has started but not answered yet has not replaced anything, so an
   * action made before it can still roll back; and a page appended by "load more" replaces the list
   * without any load starting, so `listToken` would not see it.
   */
  listRevision = 0;
  /**
   * Bumped when a load or search starts and on every navigation (`navigate`). An answer that comes back
   * with an older value is stale (another load or view superseded it) and is discarded. It guards the
   * answers of loads; it is not a list version (see `listRevision`).
   */
  listToken = 0;
  /**
   * Bumped only by `navigate` (folder, unified view, search-all, or a reset). Work that waits on a prompt
   * or on folder discovery (special-folder role flows) cancels when the user has moved to another view.
   * It is deliberately not `listToken`: a background refresh or a search is not a navigation and must not
   * cancel those flows. Do not fold it into `listToken`.
   */
  viewEpoch = 0;

  /** Rows of the list after the current replacement, indexed by id (computed once per change). */
  private rowIndex = $derived(indexMap(this.messages.map((m) => m.id)));

  /** The list is on screen but the server has not confirmed it yet (the refresh icon spins). */
  get syncing() {
    return this.listLoading && this.messages.length > 0 && !this.searchActive;
  }

  /** Rows from the local index that the server list has not replaced yet: display-only. */
  get displayOnly() {
    return this.messages.some((m) => m.state === "display" && m.source === "index");
  }

  /** Whether "load more" can fetch another page of the open folder or view. */
  get hasMore() {
    if (this.searchActive) return false;
    if (!this.unified && this.displayOnly) return false;
    if (this.conversationMode) return this.conversationCursor !== null;
    return this.unified ? this.unifiedCursor !== null : this.messages.length < this.total;
  }

  /** Finds a loaded row by id (its `refKey`). */
  find(id: string | null): ListRow | undefined {
    const i = id === null ? undefined : this.rowIndex.get(id);
    return i === undefined ? undefined : this.messages[i];
  }

  /** Replaces the rows on screen. Every replacement goes through here so `listRevision` moves with it (unless merging a streamed account). */
  replace(rows: ListRow[], bumpRevision = true) {
    if (bumpRevision) this.listRevision++;
    this.messages = rows;
  }

  /** Bumps a single account's revision so stale optimistic rollbacks for that account are invalidated without affecting other accounts. */
  bumpAccountRevision(accountId: string) {
    this.accountRevisions.set(accountId, (this.accountRevisions.get(accountId) ?? 0) + 1);
  }

  /** Advances and returns the request sequence number for an account's unified fetch. */
  nextAccountSeq(accountId: string): number {
    const next = (this.accountSeq.get(accountId) ?? 0) + 1;
    this.accountSeq.set(accountId, next);
    return next;
  }

  /** Starts a load (folder, unified or search) and returns its token; any load started before is now stale. */
  startLoad(): number {
    return ++this.listToken;
  }

  /** A navigation: cancels every load in flight and every flow waiting on the current view. */
  navigate() {
    this.listToken++;
    this.viewEpoch++;
    this.emptyPage = null;
    this.pendingRefreshAccounts.clear();
  }
}
