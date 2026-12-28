// Application state, held in memory. The only mail data on disk is the backend's
// encrypted header index (sender, subject, date, flags, preview), shown first
// while the server answers; it can be switched off and erased in Settings.
//
// This file is the composition root and a thin facade: the state lives in the domain stores (./stores),
// and the logic in focused modules under ./mail, each of which receives only the narrow context it uses
// (see the `*Context` interfaces there). Rows are identified by `ref: MessageRef` (see mail/rows.ts);
// selection, cursor, the open message, the context menu, the drag gesture and the delete prompt all hold
// row ids derived from refs.
import { api } from "./api";
import { createBadgeSync } from "./taskbar-badge";
import type { QuickFilter, ReadingSettings } from "./list-actions";
import type { ComposeHandoff } from "./compose-handoff";
import type { ComposeDraft } from "./format";
import { t } from "#lib/i18n";
import type {
  Account,
  Address,
  Folder,
  FolderSnapshot,
  ForwardAttachments,
  MailtoDraft,
  MessageRef,
  OptimizeSummary,
  SavedSignature,
  SearchFilters,
  SearchScope,
  Signature,
  SignatureDefaultKind,
  SpecialFolders,
  SpecialRole,
  DraftRef,
  RateLimitEvent,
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
import { UiStore, type Location } from "./stores/ui.svelte";
import { ComposeStore, type UnsentMessage } from "./stores/compose.svelte";
import { ReaderStore } from "./stores/reader.svelte";
import { ListStore, type UnifiedView } from "./stores/list.svelte";
import { SelectionStore } from "./stores/selection.svelte";
import { AccountsStore } from "./stores/accounts.svelte";
import { PrefsStore } from "./stores/prefs.svelte";
import { UndoMoveStack } from "./undo-move";

export type { UnifiedView };

class MailStore {
  /** Accounts, folders, unread counts and the per-account sidebar state (see stores/accounts.svelte.ts). */
  readonly accounts = new AccountsStore();
  /** Notification, reading and badge preferences, and the signature settings (see stores/prefs.svelte.ts). */
  readonly prefs = new PrefsStore();
  /** Open dialogs, the row menu, the delete prompt, the drag feedback and the pointer gesture (see stores/ui.svelte.ts). */
  readonly ui = new UiStore();
  /** The open message and its body (see stores/reader.svelte.ts). */
  readonly reader = new ReaderStore();
  /** The open composer (modal or inline) and the unsent messages waiting for it. */
  readonly composer = new ComposeStore();
  /** The list on screen and where it comes from (see stores/list.svelte.ts). */
  readonly list = new ListStore();
  /** The selection, cursor and quick filter over the list (see stores/selection.svelte.ts). */
  readonly selection = new SelectionStore(this.list, this.reader);
  /** In-memory session stack of undoable move/archive/junk/Trash group ids (#218). */
  readonly undoMoves = new UndoMoveStack();

  private badgeSync = createBadgeSync((count) => api.setTaskbarBadge(count));

  // ---------- Derived ----------

  /** The location messages are read from: the open message's, else the open folder. */
  get activeLocation(): Location | null {
    return this.reader.openRef ?? (this.list.unified ? null : this.list.current);
  }

  get activeAccount(): Account | null {
    return this.accounts.find(this.activeLocation?.accountId);
  }

  get currentAccount(): Account | null {
    return this.accounts.find(this.list.current?.accountId);
  }

  get currentFolder(): Folder | null {
    const c = this.list.current;
    return c ? this.accounts.folder(c.accountId, c.folder) : null;
  }

  /** Heading of the open unified view. */
  get unifiedTitle() {
    if (this.list.unifiedView === "unseen") return t("unified.title.unseen");
    if (this.list.unifiedView === "flagged") return t("unified.title.flagged");
    if (this.list.unifiedView === "search") return t("unified.title.search");
    return t("unified.title.all");
  }

  /** Pushes the unified unread total to the taskbar badge (debounced; call after counts or the setting change). */
  syncTaskbarBadge() {
    this.badgeSync.update(this.accounts.unifiedUnseen, this.prefs.taskbarBadge);
  }

  /** The single account all given rows belong to, or null. */
  rowsAccount(keys: string[]): string | null {
    return selection.rowsAccount(this, keys);
  }

  get selectionAccount(): string | null {
    return this.rowsAccount([...this.selection.selected]);
  }

  /** The resolved role of a loaded folder (null when it has none or is not loaded). */
  folderRole(accountId: string, folder: string): string | null {
    return accounts.folderRole(this, accountId, folder);
  }

  /** The folder role of a list row. */
  roleOfRow(key: string | null): string | null {
    const row = this.list.find(key);
    return row ? this.folderRole(rowAccountId(row), rowFolderName(row)) : null;
  }

  /** Rows waiting for the delete confirmation. */
  get pendingDelete(): string[] | null {
    const pending = this.ui.pending;
    return pending ? pending.groups.flatMap((g: Group) => g.keys) : null;
  }

  /** What the confirmation covers: rows deleted for good, and rows that are only moved to Trash. */
  get pendingDeleteCounts(): { permanent: number; moved: number } | null {
    const keys = this.pendingDelete;
    const pending = this.ui.pending;
    return keys && pending ? { permanent: keys.length - pending.moved, moved: pending.moved } : null;
  }

  cancelDelete() {
    this.ui.pending = null;
  }

  // ---------- Accounts and folders ----------

  init() { return accounts.init(this); }
  refreshStatus(accountId: string, paths?: string[]) { return accounts.refreshStatus(this, accountId, paths); }
  rememberRecipients(accountId: string, messages: Parameters<typeof accounts.rememberRecipients>[2]) { accounts.rememberRecipients(this, accountId, messages); }
  watcherStatus(event: WatcherStatusEvent) { accounts.watcherStatus(this, event); }
  rateLimitChanged(event: RateLimitEvent) { accounts.rateLimitChanged(this, event); }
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
  setForgottenAttachmentCheck(enabled: boolean) { prefs.setForgottenAttachmentCheck(this, enabled); }
  setNotificationSound(enabled: boolean) { return prefs.setNotificationSound(this, enabled); }
  setNotifications(enabled: boolean) { return prefs.setNotifications(this, enabled); }
  setConversations(enabled: boolean) { return prefs.setConversations(this, enabled); }
  setListAuthenticityMarker(enabled: boolean) { return prefs.setListAuthenticityMarker(this, enabled); }
  setCheckInterval(accountId: string, minutes: number | null) { return prefs.setCheckInterval(this, accountId, minutes); }
  /** A notification button (Reply / Flag / Delete) that could not run: the app's usual error toast. */
  reportToastError(action: string, error: unknown) { prefs.reportToastError(action, error); }

  // ---------- The list ----------

  loadList(showCached = false, merge = false) { return list.loadList(this, showCached, merge); }
  refreshUnifiedAccount(accountId: string) { return list.refreshUnifiedAccount(this, accountId); }
  resetList() { list.resetList(this); }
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
  // Both are keyboard-only (arrows, Shift+arrows, next/previous shortcuts): they turn on the list's focus ring.
  moveCursor(delta: number) { this.ui.keyboardCursor = true; selection.moveCursor(this, delta); }
  extendSelection(delta: number) { this.ui.keyboardCursor = true; selection.extendSelection(this, delta); }
  openMenu(at: { x: number; y: number } | null, key: string) { selection.openMenu(this, at, key); }
  closeMenu() { selection.closeMenu(this); }
  requestMoveMenu() { selection.requestMoveMenu(this); }

  // ---------- Drag ----------

  beginPointerMove(key: string, pointerId: number, x: number, y: number) { drag.beginPointerMove(this, key, pointerId, x, y); }
  updatePointerMove(pointerId: number, x: number, y: number) { return drag.updatePointerMove(this, pointerId, x, y); }
  cancelPointerMove(pointerId?: number) { drag.cancelGesture(this, pointerId); }
  updateDragHover(target: Location | null) { drag.updateDragHover(this, target); }
  endPointerMove(pointerId: number, target: Location | null) { return drag.endPointerMove(this, pointerId, target); }

  // ---------- Actions (one batch implementation each; a single row is a batch of one) ----------

  setSeen(keys: string[], seen: boolean) { return actions.setFlag(this, keys, "seen", seen); }
  setFlagged(keys: string[], flagged: boolean) { return actions.setFlag(this, keys, "flagged", flagged); }
  toggleFlagged(keys: string[]) { return actions.toggleFlagged(this, keys); }
  toggleRead(keys: string[]) { return actions.toggleRead(this, keys); }
  requestDelete(rows: string[] | null = null) { return actions.requestDelete(this, rows); }
  confirmDelete() { return actions.confirmDelete(this); }
  deleteRows(keys: string[], allowPermanent = false) { return actions.deleteRows(this, keys, allowPermanent); }
  reportSpam(spam: boolean, keys: string[] = [...this.selection.selected]) { return actions.reportSpam(this, spam, keys); }
  moveToSpecial(role: "archive" | "junk", keys: string[] = [...this.selection.selected]) { return actions.moveToSpecial(this, role, keys); }
  moveSelected(accountId: string, target: string, keys: string[] = [...this.selection.selected]) { return actions.moveRows(this, accountId, target, keys); }
  undoLastMove() { return actions.undoLastMove(this); }
  undoMove(groupId: number) { return actions.undoMoveById(this, groupId); }

  // ---------- Reader ----------

  open(key: string) { return reader.open(this, key); }
  openByRef(ref: MessageRef) { return reader.openRef(this, ref); }
  closeReader() { this.reader.close(); }
  dropJunkImageDetails(accountId: string) { reader.dropJunkImageDetails(this, accountId); }
  showRemoteImages() { return reader.showRemoteImages(this); }
  loadTrustedSenders() { return reader.loadTrustedSenders(this); }
  trustSender(email: string) { return reader.trustSender(this, email); }
  untrustSenders(emails: string[]) { return reader.untrustSenders(this, emails); }
  saveAttachment(ref: MessageRef, index: number) { return reader.saveAttachment(this, ref, index); }
  openAttachment(ref: MessageRef, index: number, size = 0) { return reader.openAttachment(this, ref, index, size); }

  // ---------- Compose ----------

  startCompose(mode: "new" | "reply" | "replyAll" | "forward") { compose.startCompose(this, mode); }
  composeTo(address: Address) { compose.composeTo(this, address); }
  composeMailto(mailto: MailtoDraft) { compose.composeMailto(this, mailto); }
  composeFor(key: string, mode: "reply" | "replyAll" | "forward") { return compose.composeFor(this, key, mode); }
  popOutCompose(draft: ComposeDraft, handoff: ComposeHandoff) { return compose.popOutCompose(this, draft, handoff); }
  closeCompose() { compose.closeCompose(this); }
  restoreUnsent(message: UnsentMessage) { compose.restoreUnsent(this, message); }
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
}

export type { MailStore };
export const mail = new MailStore();

// Address book (2.0 #229): the store is the composition point for the contacts view, the card and the recipient list.
export { contacts } from "./stores/contacts.svelte";
