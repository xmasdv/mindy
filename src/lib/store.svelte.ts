// Application state, held in memory. The only mail data on disk is the backend's
// encrypted header index (sender, subject, date, flags, preview), shown first
// while the server answers; it can be switched off and erased in Settings.
//
// This file is the reactive state and a thin facade: the logic lives in focused modules under
// ./mail (accounts, list, selection, drag, actions, reader, compose, signatures, prefs). Rows are
// identified by `ref: MessageRef` (see mail/rows.ts); selection, cursor, the open message, the
// context menu, the drag gesture and the delete prompt all hold row ids derived from refs.
import { api } from "./api";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { indexMap } from "./selection";
import { createBadgeSync } from "./taskbar-badge";
import type { QuickFilter, ReadingSettings } from "./list-actions";
import type { ComposeDraft } from "./format";
import { tr } from "#lib/locale.svelte";
import type {
  Account,
  Address,
  Folder,
  FolderSnapshot,
  FolderStatus,
  ForwardAttachments,
  ListRow,
  MessageDetail,
  MessageRef,
  OptimizeSummary,
  SavedSignature,
  SearchFilters,
  SearchScope,
  Signature,
  SignatureDefaultKind,
  SpecialFolders,
  SpecialRole,
  UnifiedCursor,
  UnifiedFailure,
  DraftRef,
  WatcherStatusEvent,
} from "./types";
import * as accounts from "./mail/accounts";
import * as actions from "./mail/actions";
import * as compose from "./mail/compose";
import * as drag from "./mail/drag";
import * as list from "./mail/list";
import * as prefs from "./mail/prefs";
import * as reader from "./mail/reader";
import * as selection from "./mail/selection";
import * as signatures from "./mail/signatures";
import { rowAccountId, rowFolderName, type Group } from "./mail/rows";

export type UnifiedView = "all" | "unseen" | "flagged" | "search";

interface Location {
  accountId: string;
  folder: string;
}

class MailStore {
  accounts = $state<Account[]>([]);
  accountsLoaded = $state(false);
  accountsError = $state<string | null>(null);

  folders = $state<Record<string, Folder[]>>({});
  foldersLoading = $state<Record<string, boolean>>({});
  foldersError = $state<Record<string, string | null>>({});
  expanded = $state<Record<string, boolean>>({});

  current = $state<Location | null>(null);

  /** "All inboxes": the INBOX of every account merged newest first. */
  unified = $state(false);
  /** Which unified view is open: all inboxes, unread, or flagged (INBOX of every account). */
  unifiedView = $state<UnifiedView>("all");
  unifiedFailures = $state<UnifiedFailure[]>([]);
  /** The running "search all accounts" (view "search"); kept so Refresh and Retry repeat it. */
  allSearch = $state<{ query: string; filters: SearchFilters; scope: SearchScope } | null>(null);

  /** Unread counts from IMAP STATUS: account id -> folder path -> status. */
  status = $state<Record<string, Record<string, FolderStatus>>>({});
  notificationsEnabled = $state(true);
  notificationSound = $state(true);
  /** Accounts whose background mail watcher is failing, with the error. */
  watcherErrors = $state<Record<string, string>>({});

  /** Addresses learned from loaded messages only, scoped to the account and session. */
  recipientMemory = $state<Record<string, Address[]>>({});

  // ---- The list on screen. Rows carry `ref`; ids are row keys (interned refKeys). ----
  messages = $state<ListRow[]>([]);
  total = $state(0);
  page = $state(0);
  listLoading = $state(false);
  loadingMore = $state(false);
  listError = $state<string | null>(null);
  /** Why the server list could not replace the cached rows on screen (shown with a Retry). */
  syncError = $state<string | null>(null);
  searchActive = $state(false);
  searchQuery = $state("");
  /** Quick filter over the loaded list only (client-side); reset whenever the folder changes. */
  quickFilter = $state<QuickFilter>("all");

  /** Selected rows (a Set of row ids, replaced as a whole on every change), the range anchor and the keyboard cursor. */
  selected = $state<ReadonlySet<string>>(new SvelteSet<string>());
  selectionAnchor = $state<string | null>(null);
  cursorKey = $state<string | null>(null);
  batchBusy = $state(false);
  specialBusy = $state(false);
  /**
   * The context menu: where it opened (`at`; null anchors it to its first row, as the keyboard does) and the
   * rows it acts on. Closed when any of them leaves the list.
   */
  menu = $state<{ at: { x: number; y: number } | null; rows: string[] } | null>(null);
  /** The "delete permanently" prompt: the exact refs (grouped by folder generation). Dropped when any leaves the list. */
  pending = $state<actions.PendingDelete | null>(null);

  /** The "Carpetas especiales" dialog: opened by the user, or to ask for a role an action needs. */
  specialDialog = $state<{ accountId: string; focus: SpecialRole | null; asking: boolean; resolve: ((saved: boolean) => void) | null } | null>(null);

  /** Pointer drag: the rows being dragged (keys), the folder under the cursor, and the armed gesture (refs). */
  dragRows = $state<string[]>([]);
  dragHover = $state<Location | null>(null);
  gesture: drag.Gesture | null = null;

  // ---- The reader. ----
  openKey = $state<string | null>(null);
  /** The ref of the open message (set when it opens; the detail carries the same ref). */
  openRef = $state<MessageRef | null>(null);
  detail = $state<MessageDetail | null>(null);
  detailLoading = $state(false);
  detailError = $state<string | null>(null);
  trustedSenders = $state<string[]>([]);
  /** In-memory only; keyed by `refKey(ref)`, each detail carries its ref. */
  detailCache = new SvelteMap<string, MessageDetail>();
  detailToken = 0;
  readTimer: ReturnType<typeof setTimeout> | undefined;

  compose = $state<ComposeDraft | null>(null);
  /** Unsent messages (undone or failed sends) waiting for the open composer to close (see mail/compose.ts). */
  unsent: compose.UnsentMessage[] = [];
  /** The open composer is the inline one in the reader (replies and forwards) rather than the modal. */
  composeInline = $state(false);
  /** Registered by the inline composer: saves its draft and closes it; false when it must stay open. */
  inlineCloser: (() => Promise<boolean>) | null = null;
  addAccountOpen = $state(false);

  /** Saved signatures and the default signature id per account id (settings, not mail). */
  signatures = $state<Signature[]>([]);
  signatureDefaults = $state<Record<string, string>>({});
  /** Default signature id per account id for replies and forwards. */
  signatureReplyDefaults = $state<Record<string, string>>({});
  pendingSignatureDeletes = $state<string[]>([]);
  signaturesLoading: Promise<void> | null = null;

  /** "Mark as read" preference (a UI setting, kept in localStorage like the theme). */
  reading = $state<ReadingSettings>(prefs.loadReading());
  /** Show the unread total on the taskbar icon (a UI setting kept in localStorage). */
  taskbarBadge = $state(prefs.loadTaskbarBadge());
  private badgeSync = createBadgeSync((count) => api.setTaskbarBadge(count));

  // ---- Internal (used by the mail modules). ----
  /** Bumped on every list replacement: an optimistic rollback only runs on the very list it was made on. */
  listRevision = 0;
  listToken = 0;
  /** Bumped when the user navigates (folder, unified view, search-all): work waiting on a prompt or folder discovery then cancels. */
  viewEpoch = 0;
  /** UIDVALIDITY of the folder list on screen (a page of another one is never appended). */
  listValidity: number | null = null;
  unifiedCursor: UnifiedCursor | null = null;
  unlistenMail: (() => void) | null = null;
  refreshTimer: ReturnType<typeof setTimeout> | undefined;

  // ---------- Derived ----------

  /** The list is on screen but the server has not confirmed it yet (the refresh icon spins). */
  get syncing() {
    return this.listLoading && this.messages.length > 0 && !this.searchActive;
  }

  /** Rows from the local index that the server list has not replaced yet: display-only. */
  get displayOnly() {
    return this.messages.some((m) => m.state === "display" && m.source === "index");
  }

  get hasMore() {
    if (this.searchActive) return false;
    if (!this.unified && this.displayOnly) return false;
    return this.unified ? this.unifiedCursor !== null : this.messages.length < this.total;
  }

  /** The list after the quick filter, and the position of every row in it (computed once per change, not per row). */
  visibleMessages = $derived.by(() => selection.visibleMessages(this));
  visibleIndex = $derived(indexMap(this.visibleMessages.map((m) => m.id)));
  /** Position of every loaded row by id. */
  private rowIndex = $derived(indexMap(this.messages.map((m) => m.id)));

  /** The location messages are read from: the open message's, else the open folder. */
  get activeLocation(): Location | null {
    return this.openRef ?? (this.unified ? null : this.current);
  }

  get activeAccount(): Account | null {
    return this.accounts.find((a) => a.id === this.activeLocation?.accountId) ?? null;
  }

  get currentAccount(): Account | null {
    return this.accounts.find((a) => a.id === this.current?.accountId) ?? null;
  }

  get currentFolder(): Folder | null {
    const c = this.current;
    if (!c) return null;
    return this.folders[c.accountId]?.find((f) => f.path === c.folder) ?? null;
  }

  /** Heading of the open unified view. */
  get unifiedTitle() {
    if (this.unifiedView === "unseen") return tr("Unread", "No leídos");
    if (this.unifiedView === "flagged") return tr("Flagged", "Destacados");
    if (this.unifiedView === "search") return tr("Search results", "Resultados de búsqueda");
    return tr("All inboxes", "Todas las bandejas de entrada");
  }

  /** Unread messages across every account's INBOX. */
  get unifiedUnseen() {
    return this.accounts.reduce((n, a) => n + this.unseenOf(a.id, "INBOX"), 0);
  }

  unseenOf(accountId: string, path: string) {
    return this.status[accountId]?.[path]?.unseen ?? 0;
  }

  /** Pushes the unified unread total to the taskbar badge (debounced; call after counts or the setting change). */
  syncTaskbarBadge() {
    this.badgeSync.update(this.unifiedUnseen, this.taskbarBadge);
  }

  /** Finds a list row by id (its `refKey`). */
  find(id: string | null): ListRow | undefined {
    const i = id === null ? undefined : this.rowIndex.get(id);
    return i === undefined ? undefined : this.messages[i];
  }

  /** The single account all given rows belong to, or null. */
  rowsAccount(keys: string[]): string | null {
    return selection.rowsAccount(this, keys);
  }

  get selectionAccount(): string | null {
    return this.rowsAccount([...this.selected]);
  }

  /** The resolved role of a loaded folder (null when it has none or is not loaded). */
  folderRole(accountId: string, folder: string): string | null {
    return accounts.folderRole(this, accountId, folder);
  }

  /** The folder role of a list row. */
  roleOfRow(key: string | null): string | null {
    const row = this.find(key);
    return row ? this.folderRole(rowAccountId(row), rowFolderName(row)) : null;
  }

  /** Rows waiting for the delete confirmation. */
  get pendingDelete(): string[] | null {
    return this.pending ? this.pending.groups.flatMap((g: Group) => g.keys) : null;
  }

  /** What the confirmation covers: rows deleted for good, and rows that are only moved to Trash. */
  get pendingDeleteCounts(): { permanent: number; moved: number } | null {
    const keys = this.pendingDelete;
    return keys && this.pending ? { permanent: keys.length - this.pending.moved, moved: this.pending.moved } : null;
  }

  cancelDelete() {
    this.pending = null;
  }

  // ---------- Accounts and folders ----------

  init() { return accounts.init(this); }
  refreshStatus(accountId: string, paths?: string[]) { return accounts.refreshStatus(this, accountId, paths); }
  rememberRecipients(accountId: string, messages: Parameters<typeof accounts.rememberRecipients>[2]) { accounts.rememberRecipients(this, accountId, messages); }
  watcherStatus(event: WatcherStatusEvent) { accounts.watcherStatus(this, event); }
  loadAccounts() { return accounts.loadAccounts(this); }
  expandAndOpenInbox(accountId: string) { return accounts.expandAndOpenInbox(this, accountId); }
  loadFolders(accountId: string) { return accounts.loadFolders(this, accountId); }
  loadMissingFolders() { accounts.loadMissingFolders(this); }
  clickAccount(accountId: string) { return accounts.clickAccount(this, accountId); }
  accountAdded(account: Account) { return accounts.accountAdded(this, account); }
  accountUpdated(account: Account) { accounts.accountUpdated(this, account); }
  reorderAccounts(ids: string[]) { return accounts.reorderAccounts(this, ids); }
  removeAccount(accountId: string) { return accounts.removeAccount(this, accountId); }
  createFolder(accountId: string, name: string) { return accounts.createFolder(this, accountId, name); }
  renameFolder(accountId: string, folder: string, name: string) { return accounts.renameFolder(this, accountId, folder, name); }
  deleteFolder(accountId: string, folder: string) { return accounts.deleteFolder(this, accountId, folder); }
  moveFolder(accountId: string, folder: string, parent: string | null) { return accounts.moveFolder(this, accountId, folder, parent); }
  emptyFolder(accountId: string, folder: string, snapshot: FolderSnapshot) { return accounts.emptyFolder(this, accountId, folder, snapshot); }
  markFolderRead(accountId: string, folder: string) { return accounts.markFolderRead(this, accountId, folder); }
  openSpecialFolders(accountId: string, focus: SpecialRole | null = null) { accounts.openSpecialFolders(this, accountId, focus); }
  askForRole(accountId: string, role: SpecialRole) { return accounts.askForRole(this, accountId, role); }
  closeSpecialFolders(saved: boolean) { accounts.closeSpecialFolders(this, saved); }
  saveSpecialFolders(accountId: string, mapping: SpecialFolders) { return accounts.saveSpecialFolders(this, accountId, mapping); }
  withRole<T>(accountId: string, run: () => Promise<T>) { return accounts.withRole(this, accountId, run); }
  ensureRole(accountId: string, role: SpecialRole, load = true) { return accounts.ensureRole(this, accountId, role, load); }

  // ---------- Preferences ----------

  setTaskbarBadge(enabled: boolean) { prefs.setTaskbarBadge(this, enabled); }
  setReading(next: Partial<ReadingSettings>) { prefs.setReading(this, next); }
  setNotificationSound(enabled: boolean) { return prefs.setNotificationSound(this, enabled); }
  setNotifications(enabled: boolean) { return prefs.setNotifications(this, enabled); }
  setCheckInterval(accountId: string, minutes: number | null) { return prefs.setCheckInterval(this, accountId, minutes); }
  /** A notification button (Reply / Flag / Delete) that could not run: the app's usual error toast. */
  reportToastError(action: string, error: unknown) { prefs.reportToastError(action, error); }

  // ---------- The list ----------

  loadList(showCached = false) { return list.loadList(this, showCached); }
  loadMore() { return list.loadMore(this); }
  refresh() { return list.refresh(this); }
  search(query: string) { return list.search(this, query); }
  clearSearch() { return list.clearSearch(this); }
  searchAll(query: string, filters: SearchFilters, scope: SearchScope) { return list.searchAll(this, query, filters, scope); }
  selectUnified(view: UnifiedView = "all") { return list.selectUnified(this, view); }
  selectFolder(accountId: string, folder: string) { return list.selectFolder(this, accountId, folder); }

  // ---------- Selection, cursor, menu ----------

  setQuickFilter(filter: QuickFilter) { selection.setQuickFilter(this, filter); }
  selectAllVisible() { selection.selectAllVisible(this); }
  clearSelection() { selection.clearSelection(this); }
  selectRow(key: string, toggle: boolean, range: boolean) { selection.selectRow(this, key, toggle, range); }
  clickRow(key: string, toggle: boolean, range: boolean) { selection.clickRow(this, key, toggle, range); }
  moveCursor(delta: number) { selection.moveCursor(this, delta); }
  extendSelection(delta: number) { selection.extendSelection(this, delta); }
  openMenu(at: { x: number; y: number } | null, key: string) { selection.openMenu(this, at, key); }
  closeMenu() { selection.closeMenu(this); }
  requestMoveMenu() { selection.requestMoveMenu(this); }

  // ---------- Drag ----------

  beginPointerMove(key: string, pointerId: number, x: number, y: number) { drag.beginPointerMove(this, key, pointerId, x, y); }
  updatePointerMove(pointerId: number, x: number, y: number) { return drag.updatePointerMove(this, pointerId, x, y); }
  cancelPointerMove(pointerId?: number) { drag.cancelGesture(this, pointerId); }
  updateDragHover(target: Location | null) { drag.updateDragHover(this, target); }
  endPointerMove(pointerId: number, target: Location | null) { return drag.endPointerMove(this, pointerId, target); }
  /** A pointer is down on a row (armed or already dragging). */
  get pointerArmed() {
    return this.gesture !== null;
  }

  // ---------- Actions (one batch implementation each; a single row is a batch of one) ----------

  setSeen(keys: string[], seen: boolean) { return actions.setFlag(this, keys, "seen", seen); }
  setFlagged(keys: string[], flagged: boolean) { return actions.setFlag(this, keys, "flagged", flagged); }
  toggleFlagged(keys: string[]) { return actions.toggleFlagged(this, keys); }
  toggleRead(keys: string[]) { return actions.toggleRead(this, keys); }
  requestDelete(rows: string[] | null = null) { return actions.requestDelete(this, rows); }
  confirmDelete() { return actions.confirmDelete(this); }
  deleteRows(keys: string[], allowPermanent = false) { return actions.deleteRows(this, keys, allowPermanent); }
  reportSpam(spam: boolean, keys: string[] = [...this.selected]) { return actions.reportSpam(this, spam, keys); }
  moveToSpecial(role: "archive" | "junk", keys: string[] = [...this.selected]) { return actions.moveToSpecial(this, role, keys); }
  moveSelected(accountId: string, target: string, keys: string[] = [...this.selected]) { return actions.moveRows(this, accountId, target, keys); }

  // ---------- Reader ----------

  open(key: string) { return reader.open(this, key); }
  openByRef(ref: MessageRef) { return reader.openRef(this, ref); }
  closeReader() { reader.closeReader(this); }
  showRemoteImages() { return reader.showRemoteImages(this); }
  loadTrustedSenders() { return reader.loadTrustedSenders(this); }
  trustSender(email: string) { return reader.trustSender(this, email); }
  untrustSenders(emails: string[]) { return reader.untrustSenders(this, emails); }
  saveAttachment(ref: MessageRef, index: number) { return reader.saveAttachment(this, ref, index); }
  openAttachment(ref: MessageRef, index: number, size = 0) { return reader.openAttachment(this, ref, index, size); }

  // ---------- Compose ----------

  startCompose(mode: "new" | "reply" | "replyAll" | "forward") { compose.startCompose(this, mode); }
  composeFor(key: string, mode: "reply" | "replyAll" | "forward") { return compose.composeFor(this, key, mode); }
  popOutCompose(draft: ComposeDraft) { compose.popOutCompose(this, draft); }
  closeCompose() { compose.closeCompose(this); }
  restoreUnsent(message: compose.UnsentMessage) { compose.restoreUnsent(this, message); }
  resumeDraft(draft: DraftRef) { return compose.resumeDraft(this, draft); }
  draftsChanged(accountId: string) { return compose.draftsChanged(this, accountId); }
  send(
    draft: ComposeDraft,
    recipients: { to: string[]; cc: string[]; bcc: string[] },
    content: { html: string; text: string; attachments: { path: string }[]; forward: ForwardAttachments | null },
    identityId: string | null = null,
    saved: DraftRef | null = null,
  ) {
    return compose.send(this, draft, recipients, content, identityId, saved);
  }

  // ---------- Signatures ----------

  ensureSignatures() { return signatures.ensureSignatures(this); }
  loadSignatures() { return signatures.loadSignatures(this); }
  defaultSignature(accountId: string, kind: SignatureDefaultKind = "new") { return signatures.defaultSignature(this, accountId, kind); }
  saveSignature(signature: Signature, skipImages?: string[]): Promise<SavedSignature> { return signatures.saveSignature(this, signature, skipImages); }
  optimizeSignatures(): Promise<OptimizeSummary> { return signatures.optimizeSignatures(this); }
  deleteSignature(id: string) { return signatures.deleteSignature(this, id); }
  softDeleteSignature(signature: Signature, seconds?: number) { signatures.softDeleteSignature(this, signature, seconds); }
  setDefaultSignature(accountId: string, signatureId: string | null, kind: SignatureDefaultKind) { return signatures.setDefaultSignature(this, accountId, signatureId, kind); }
  /** Saved signatures without those waiting to be deleted. */
  get visibleSignatures(): Signature[] {
    return this.signatures.filter((s) => !this.pendingSignatureDeletes.includes(s.id));
  }
}

export type { MailStore };
export const mail = new MailStore();
