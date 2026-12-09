// In-memory application state. Mail data never leaves memory (S4).
import { api, errorMessage, onMailEvents, PAGE_SIZE } from "./api";
import { emptyDraft, forwardDraft, isInbox, replyDraft, type ComposeDraft } from "./format";
import { toasts } from "./toast.svelte";
import type {
  Account,
  Address,
  Folder,
  FolderStatus,
  ForwardAttachments,
  MessageDetail,
  MessageSummary,
  Signature,
  UnifiedCursor,
  UnifiedFailure,
} from "./types";

interface Location {
  accountId: string;
  folder: string;
}

function byNewest(a: MessageSummary, b: MessageSummary): number {
  const da = a.date ? Date.parse(a.date) : NaN;
  const db = b.date ? Date.parse(b.date) : NaN;
  if (!Number.isNaN(da) && !Number.isNaN(db) && da !== db) return db - da;
  return b.uid - a.uid;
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
  unifiedFailures = $state<UnifiedFailure[]>([]);
  /** Where the open message lives (differs per row in the unified list). */
  openLoc = $state<Location | null>(null);

  /** Unread counts from IMAP STATUS: account id -> folder path -> status. */
  status = $state<Record<string, Record<string, FolderStatus>>>({});
  notificationsEnabled = $state(true);

  /** Addresses learned from loaded messages only, scoped to the account and session. */
  recipientMemory = $state<Record<string, Address[]>>({});

  private rememberRecipients(accountId: string, messages: (MessageSummary | MessageDetail)[]) {
    const addresses = this.recipientMemory[accountId] ?? [];
    const known = new Set(addresses.map((a) => a.email.trim().toLowerCase()));
    for (const message of messages) {
      const all = [...message.from, ...message.to, ...("cc" in message ? [...message.cc, ...message.replyTo] : [])];
      for (const address of all) {
        const key = address.email.trim().toLowerCase();
        if (key && !known.has(key)) {
          known.add(key);
          addresses.push({ ...address });
        }
      }
    }
    this.recipientMemory[accountId] = addresses;
  }

  messages = $state<MessageSummary[]>([]);
  total = $state(0);
  page = $state(0);
  listLoading = $state(false);
  loadingMore = $state(false);
  listError = $state<string | null>(null);

  searchActive = $state(false);
  searchQuery = $state("");

  cursorUid = $state<number | null>(null);
  openUid = $state<number | null>(null);
  detail = $state<MessageDetail | null>(null);
  detailLoading = $state(false);
  detailError = $state<string | null>(null);

  trustedSenders = $state<string[]>([]);

  compose = $state<ComposeDraft | null>(null);
  addAccountOpen = $state(false);
  settingsOpen = $state(false);

  /** Saved signatures and the default signature id per account id (settings, not mail). */
  signatures = $state<Signature[]>([]);
  signatureDefaults = $state<Record<string, string>>({});
  private signaturesLoading: Promise<void> | null = null;

  /** In-memory only; cleared when the app closes. */
  private detailCache = new Map<string, MessageDetail>();
  private listToken = 0;
  private detailToken = 0;
  private unifiedCursor: UnifiedCursor | null = null;
  private rowIds = new Map<string, number>();
  private nextRowId = 1;
  private unlistenMail: (() => void) | null = null;
  private refreshTimer: ReturnType<typeof setTimeout> | undefined;

  get hasMore() {
    if (this.searchActive) return false;
    return this.unified ? this.unifiedCursor !== null : this.messages.length < this.total;
  }

  /** The location messages are read from: the open message's in the unified list. */
  get activeLocation(): Location | null {
    return this.unified ? this.openLoc : this.current;
  }

  get activeAccount(): Account | null {
    return this.accounts.find((a) => a.id === this.activeLocation?.accountId) ?? null;
  }

  /** Unread messages across every account's INBOX. */
  get unifiedUnseen() {
    return this.accounts.reduce((n, a) => n + this.unseenOf(a.id, "INBOX"), 0);
  }

  unseenOf(accountId: string, path: string) {
    return this.status[accountId]?.[path]?.unseen ?? 0;
  }

  /** Row id of a list item: its UID, or a unique id in the unified list. */
  rowId(m: MessageSummary) {
    return m.rowId ?? m.uid;
  }

  /** Where a list item lives. */
  private locationOf(m: MessageSummary | undefined): Location | null {
    return m?.accountId && m.folder ? { accountId: m.accountId, folder: m.folder } : this.current;
  }

  /** Identifies the list on screen, to drop results that arrive after it changed. */
  private viewKey() {
    return this.unified ? "unified" : this.current ? `${this.current.accountId}\u0000${this.current.folder}` : "";
  }

  private tagRows(list: MessageSummary[]): MessageSummary[] {
    return list.map((m) => {
      const key = `${m.accountId}\u0000${m.folder}\u0000${m.uid}`;
      let rowId = this.rowIds.get(key);
      if (rowId === undefined) {
        rowId = this.nextRowId++;
        this.rowIds.set(key, rowId);
      }
      return { ...m, rowId };
    });
  }

  get currentAccount(): Account | null {
    return this.accounts.find((a) => a.id === this.current?.accountId) ?? null;
  }

  get currentFolder(): Folder | null {
    const c = this.current;
    if (!c) return null;
    return this.folders[c.accountId]?.find((f) => f.path === c.folder) ?? null;
  }

  private cacheKey(accountId: string, folder: string, uid: number) {
    return `${accountId}\u0000${folder}\u0000${uid}`;
  }


  // ---------- Accounts ----------

  async init() {
    await this.loadAccounts();
    void this.ensureSignatures();
    void this.startMailEvents();
    void api.getNotificationsEnabled().then(
      (enabled) => (this.notificationsEnabled = enabled),
      () => {},
    );
    for (const account of this.accounts) void this.refreshStatus(account.id);
    const first = this.accounts[0];
    if (first) await this.expandAndOpenInbox(first.id);
  }

  // ---------- Unread counts, notifications, live updates ----------

  /** Reads unread counts for folders; badges are best effort, errors are ignored. */
  async refreshStatus(accountId: string, paths: string[] = ["INBOX"]) {
    try {
      const results = await api.folderStatus(accountId, paths);
      if (!this.accounts.some((a) => a.id === accountId)) return;
      const known = (this.status[accountId] ??= {});
      for (const r of results) known[r.path] = r;
    } catch {
      /* the next event or refresh tries again */
    }
  }

  async setNotifications(enabled: boolean) {
    const before = this.notificationsEnabled;
    this.notificationsEnabled = enabled;
    try {
      await api.setNotificationsEnabled(enabled);
    } catch (e) {
      this.notificationsEnabled = before;
      toasts.error(`Could not change notifications: ${errorMessage(e)}`);
    }
  }

  private async startMailEvents() {
    if (this.unlistenMail) return;
    this.unlistenMail = await onMailEvents({
      changed: (e) => this.mailChanged(e.accountId, e.folder),
      fresh: (e) => void this.refreshStatus(e.accountId),
    });
  }

  /** A watcher saw a change: update badges and, when it is on screen, the list. */
  private mailChanged(accountId: string, folder: string) {
    void this.refreshStatus(accountId, [folder]);
    const visible = this.unified
      ? folder.toUpperCase() === "INBOX"
      : this.current?.accountId === accountId && this.current.folder === folder;
    if (!visible || this.searchActive) return;
    clearTimeout(this.refreshTimer);
    // Several events often arrive together (EXISTS, then flags).
    this.refreshTimer = setTimeout(() => void this.loadList(), 300);
  }

  async loadAccounts() {
    this.accountsError = null;
    try {
      this.accounts = await api.listAccounts();
    } catch (e) {
      this.accountsError = errorMessage(e);
    } finally {
      this.accountsLoaded = true;
    }
  }

  async expandAndOpenInbox(accountId: string) {
    this.expanded[accountId] = true;
    const folders = await this.loadFolders(accountId);
    const inbox = folders.find(isInbox) ?? folders.find((f) => f.selectable);
    if (inbox) await this.selectFolder(accountId, inbox.path);
  }

  async loadFolders(accountId: string): Promise<Folder[]> {
    this.foldersLoading[accountId] = true;
    this.foldersError[accountId] = null;
    try {
      const list = await api.listFolders(accountId);
      this.folders[accountId] = list;
      void this.refreshStatus(
        accountId,
        list.filter((f) => f.selectable).map((f) => f.path).slice(0, 60),
      );
      return list;
    } catch (e) {
      this.foldersError[accountId] = errorMessage(e);
      return [];
    } finally {
      this.foldersLoading[accountId] = false;
    }
  }

  toggleAccount(accountId: string) {
    const open = !this.expanded[accountId];
    this.expanded[accountId] = open;
    if (open && !this.folders[accountId] && !this.foldersLoading[accountId]) void this.loadFolders(accountId);
  }

  async accountAdded(account: Account) {
    if (!this.accounts.some((a) => a.id === account.id)) this.accounts.push(account);
    toasts.success(`Added ${account.email}`);
    await this.expandAndOpenInbox(account.id);
  }

  async removeAccount(accountId: string) {
    const account = this.accounts.find((a) => a.id === accountId);
    try {
      await api.removeAccount(accountId);
    } catch (e) {
      toasts.error(`Could not remove account: ${errorMessage(e)}`);
      return;
    }
    this.accounts = this.accounts.filter((a) => a.id !== accountId);
    delete this.folders[accountId];
    delete this.recipientMemory[accountId];
    delete this.status[accountId];
    delete this.expanded[accountId];
    for (const key of [...this.detailCache.keys()]) {
      if (key.startsWith(`${accountId}\u0000`)) this.detailCache.delete(key);
    }
    if (this.compose?.accountId === accountId) this.compose = null;
    delete this.signatureDefaults[accountId];
    if (this.unified) {
      if (this.accounts.length >= 2) await this.selectUnified();
      else {
        const next = this.accounts[0];
        if (next) await this.expandAndOpenInbox(next.id);
        else {
          this.unified = false;
          this.resetList();
        }
      }
    } else if (this.current?.accountId === accountId) {
      this.current = null;
      this.resetList();
      const next = this.accounts[0];
      if (next) await this.expandAndOpenInbox(next.id);
    }
    if (account) toasts.success(`Removed ${account.email}`);
  }

  // ---------- Message list ----------

  private resetList() {
    this.listToken++;
    this.messages = [];
    this.total = 0;
    this.page = 0;
    this.listError = null;
    this.listLoading = false;
    this.loadingMore = false;
    this.closeReader();
    this.cursorUid = null;
    this.unifiedCursor = null;
    this.unifiedFailures = [];
  }

  async selectUnified() {
    this.unified = true;
    this.current = null;
    this.searchActive = false;
    this.searchQuery = "";
    this.resetList();
    for (const account of this.accounts) void this.refreshStatus(account.id);
    await this.loadList();
  }

  async selectFolder(accountId: string, folder: string) {
    this.unified = false;
    this.current = { accountId, folder };
    this.searchActive = false;
    this.searchQuery = "";
    this.resetList();
    await this.loadList();
  }

  private async loadUnified() {
    const token = ++this.listToken;
    this.listLoading = true;
    this.loadingMore = false;
    this.listError = null;
    try {
      const page = await api.listUnifiedInbox(null);
      if (token !== this.listToken) return;
      for (const message of page.messages) if (message.accountId) this.rememberRecipients(message.accountId, [message]);
      this.messages = this.tagRows(page.messages);
      this.total = page.total;
      this.page = 0;
      this.unifiedCursor = page.cursor;
      this.unifiedFailures = page.failures;
      this.keepCursorValid();
    } catch (e) {
      if (token !== this.listToken) return;
      this.listError = errorMessage(e);
    } finally {
      if (token === this.listToken) this.listLoading = false;
    }
  }

  private async loadMoreUnified() {
    const cursor = this.unifiedCursor;
    if (!cursor || this.loadingMore || this.listLoading) return;
    const token = this.listToken;
    this.loadingMore = true;
    try {
      const page = await api.listUnifiedInbox(cursor);
      if (token !== this.listToken) return;
      for (const message of page.messages) if (message.accountId) this.rememberRecipients(message.accountId, [message]);
      const fresh = this.tagRows(page.messages);
      const known = new Set(this.messages.map((m) => this.rowId(m)));
      const added = fresh.filter((m) => !known.has(this.rowId(m)));
      this.messages = [...this.messages, ...added];
      this.total = page.total;
      this.unifiedFailures = page.failures;
      // Guard against an endless loop if nothing new came back.
      this.unifiedCursor = added.length ? page.cursor : null;
    } catch (e) {
      if (token === this.listToken) toasts.error(`Could not load more messages: ${errorMessage(e)}`);
    } finally {
      if (token === this.listToken) this.loadingMore = false;
    }
  }

  async loadList() {
    if (this.unified) return this.loadUnified();
    const loc = this.current;
    if (!loc) return;
    const token = ++this.listToken;
    this.listLoading = true;
    this.loadingMore = false;
    this.listError = null;
    try {
      const page = await api.listMessages(loc.accountId, loc.folder, 0, PAGE_SIZE);
      if (token !== this.listToken) return;
      this.rememberRecipients(loc.accountId, page.messages);
      this.messages = [...page.messages].sort(byNewest);
      this.total = page.total;
      this.page = 0;
      this.searchActive = false;
      this.keepCursorValid();
    } catch (e) {
      if (token !== this.listToken) return;
      this.listError = errorMessage(e);
    } finally {
      if (token === this.listToken) this.listLoading = false;
    }
  }

  async loadMore() {
    if (this.unified) return this.loadMoreUnified();
    const loc = this.current;
    if (!loc || this.loadingMore || this.listLoading || !this.hasMore) return;
    const token = this.listToken;
    const next = this.page + 1;
    this.loadingMore = true;
    try {
      const page = await api.listMessages(loc.accountId, loc.folder, next, PAGE_SIZE);
      if (token !== this.listToken) return;
      this.rememberRecipients(loc.accountId, page.messages);
      const known = new Set(this.messages.map((m) => m.uid));
      const fresh = page.messages.filter((m) => !known.has(m.uid));
      this.messages = [...this.messages, ...fresh.sort(byNewest)];
      this.total = page.total;
      this.page = next;
      // Guard against an endless loop if the server returns nothing new.
      if (!page.messages.length) this.total = this.messages.length;
    } catch (e) {
      if (token === this.listToken) toasts.error(`Could not load more messages: ${errorMessage(e)}`);
    } finally {
      if (token === this.listToken) this.loadingMore = false;
    }
  }

  async refresh() {
    if (this.searchActive) await this.search(this.searchQuery);
    else await this.loadList();
  }

  async search(query: string) {
    const loc = this.current;
    const q = query.trim();
    if (!loc) return;
    if (!q) return this.clearSearch();
    const token = ++this.listToken;
    this.searchQuery = q;
    this.searchActive = true;
    this.listLoading = true;
    this.listError = null;
    try {
      const page = await api.searchMessages(loc.accountId, loc.folder, q);
      if (token !== this.listToken) return;
      this.rememberRecipients(loc.accountId, page.messages);
      this.messages = [...page.messages].sort(byNewest);
      this.total = page.total;
      this.keepCursorValid();
    } catch (e) {
      if (token !== this.listToken) return;
      this.listError = errorMessage(e);
      this.messages = [];
    } finally {
      if (token === this.listToken) this.listLoading = false;
    }
  }

  async clearSearch() {
    if (!this.searchActive) {
      this.searchQuery = "";
      return;
    }
    this.searchActive = false;
    this.searchQuery = "";
    await this.loadList();
  }

  private keepCursorValid() {
    if (this.cursorUid !== null && !this.messages.some((m) => this.rowId(m) === this.cursorUid)) this.cursorUid = null;
  }

  /** Finds a list item by row id (its UID outside the unified list). */
  find(row: number | null) {
    return row === null ? undefined : this.messages.find((m) => this.rowId(m) === row);
  }

  moveCursor(delta: number) {
    if (!this.messages.length) return;
    const i = this.messages.findIndex((m) => this.rowId(m) === this.cursorUid);
    const next = i < 0 ? (delta > 0 ? 0 : this.messages.length - 1) : Math.min(this.messages.length - 1, Math.max(0, i + delta));
    this.cursorUid = this.rowId(this.messages[next]);
    if (next >= this.messages.length - 5) void this.loadMore();
  }

  // ---------- Reader ----------

  closeReader() {
    this.detailToken++;
    this.openUid = null;
    this.openLoc = null;
    this.detail = null;
    this.detailError = null;
    this.detailLoading = false;
  }

  /** Opens a message; `row` is its row id (its UID outside the unified list). */
  async open(row: number) {
    const summary = this.find(row);
    const loc = this.locationOf(summary);
    if (!loc) return;
    const uid = summary?.uid ?? row;
    const view = this.viewKey();
    this.cursorUid = row;
    this.openUid = row;
    this.openLoc = loc;
    if (!this.folders[loc.accountId] && !this.foldersLoading[loc.accountId]) void this.loadFolders(loc.accountId);
    this.detailError = null;
    const token = ++this.detailToken;
    const wasUnread = summary ? !summary.seen : false;
    if (summary) summary.seen = true; // optimistic: get_message marks read

    const key = this.cacheKey(loc.accountId, loc.folder, uid);
    const cached = this.detailCache.get(key);
    if (cached) {
      this.detail = cached;
      this.detailLoading = false;
      // Opening again must still mark it read on the server if it was marked unread meanwhile.
      if (wasUnread) {
        api.setFlag(loc.accountId, loc.folder, [uid], "seen", true).then(
          () => void this.refreshStatus(loc.accountId, [loc.folder]),
          (e) => {
            const m = this.viewKey() === view ? this.find(row) : undefined;
            if (m) m.seen = false;
            toasts.error(`Could not mark as read: ${errorMessage(e)}`);
          },
        );
      }
      return;
    }

    this.detail = null;
    this.detailLoading = true;
    try {
      const detail = await api.getMessage(loc.accountId, loc.folder, uid);
      this.rememberRecipients(loc.accountId, [detail]);
      this.detailCache.set(key, detail);
      if (token !== this.detailToken) return;
      this.detail = detail;
      if (wasUnread) void this.refreshStatus(loc.accountId, [loc.folder]);
    } catch (e) {
      const m = this.viewKey() === view ? this.find(row) : undefined;
      if (m && wasUnread) m.seen = false;
      if (token !== this.detailToken) return;
      this.detailError = errorMessage(e);
    } finally {
      if (token === this.detailToken) this.detailLoading = false;
    }
  }

  /** Re-fetches the open message with remote images shown (this message only). */
  async showRemoteImages() {
    const loc = this.activeLocation;
    const uid = this.find(this.openUid)?.uid ?? this.detail?.uid ?? null;
    if (!loc || uid === null) return;
    const token = ++this.detailToken;
    try {
      const detail = await api.getMessage(loc.accountId, loc.folder, uid, true);
      this.detailCache.set(this.cacheKey(loc.accountId, loc.folder, uid), detail);
      if (token === this.detailToken) this.detail = detail;
    } catch (e) {
      toasts.error(`Could not load images: ${errorMessage(e)}`);
    }
  }

  async loadTrustedSenders() {
    try {
      this.trustedSenders = await api.listTrustedSenders();
    } catch (e) {
      toasts.error(`Could not load trusted senders: ${errorMessage(e)}`);
    }
  }

  /** Always show images from this sender, then reload the open message. */
  async trustSender(email: string) {
    try {
      await api.trustSender(email);
    } catch (e) {
      toasts.error(`Could not trust sender: ${errorMessage(e)}`);
      return;
    }
    this.detailCache.clear(); // cached messages from this sender were fetched with images blocked
    await this.loadTrustedSenders();
    await this.showRemoteImages();
    toasts.success(`Images from ${email} will be shown`);
  }

  async untrustSender(email: string) {
    try {
      await api.untrustSender(email);
    } catch (e) {
      toasts.error(`Could not remove sender: ${errorMessage(e)}`);
      return;
    }
    this.detailCache.clear();
    await this.loadTrustedSenders();
  }

  /** Toggles read state of the cursor (or open) message. */
  toggleRead(uid: number) {
    const m = this.find(uid);
    if (m) void this.setSeen(uid, !m.seen);
  }

  // ---------- Optimistic message actions ----------

  async setSeen(row: number, seen: boolean) {
    const m = this.find(row);
    const loc = this.locationOf(m);
    if (!loc || !m) return;
    const view = this.viewKey();
    const before = m.seen;
    m.seen = seen;
    try {
      await api.setFlag(loc.accountId, loc.folder, [m.uid], "seen", seen);
      void this.refreshStatus(loc.accountId, [loc.folder]);
      if (!seen && this.openUid === row) this.closeReader();
    } catch (e) {
      const again = this.viewKey() === view ? this.find(row) : undefined;
      if (again) again.seen = before;
      toasts.error(`Could not mark as ${seen ? "read" : "unread"}: ${errorMessage(e)}`);
    }
  }

  async toggleFlag(row: number) {
    const m = this.find(row);
    const loc = this.locationOf(m);
    if (!loc || !m) return;
    const view = this.viewKey();
    const next = !m.flagged;
    m.flagged = next;
    try {
      await api.setFlag(loc.accountId, loc.folder, [m.uid], "flagged", next);
    } catch (e) {
      const again = this.viewKey() === view ? this.find(row) : undefined;
      if (again) again.flagged = !next;
      toasts.error(`Could not ${next ? "flag" : "unflag"} message: ${errorMessage(e)}`);
    }
  }

  private removeLocal(row: number) {
    const i = this.messages.findIndex((m) => this.rowId(m) === row);
    if (i < 0) return null;
    const message = this.messages[i];
    this.messages.splice(i, 1);
    this.total = Math.max(0, this.total - 1);
    if (this.openUid === row) this.closeReader();
    if (this.cursorUid === row) {
      const next = this.messages[Math.min(i, this.messages.length - 1)];
      this.cursorUid = next ? this.rowId(next) : null;
    }
    return { message: $state.snapshot(message) as MessageSummary, index: i };
  }

  private restoreLocal(view: string, removed: { message: MessageSummary; index: number }) {
    if (this.viewKey() !== view || this.messages.some((m) => this.rowId(m) === this.rowId(removed.message))) return;
    this.messages.splice(Math.min(removed.index, this.messages.length), 0, removed.message);
    this.total += 1;
  }

  async deleteMessage(row: number) {
    const m = this.find(row);
    const loc = this.locationOf(m);
    if (!loc || !m) return;
    const view = this.viewKey();
    const uid = m.uid;
    const removed = this.removeLocal(row);
    if (!removed) return;
    try {
      await api.deleteMessages(loc.accountId, loc.folder, [uid]);
      this.detailCache.delete(this.cacheKey(loc.accountId, loc.folder, uid));
      void this.refreshStatus(loc.accountId, [loc.folder]);
      const inTrash = this.folders[loc.accountId]?.find((f) => f.path === loc.folder)?.role === "trash";
      toasts.success(inTrash ? "Message deleted permanently" : "Moved to Trash");
    } catch (e) {
      this.restoreLocal(view, removed);
      toasts.error(`Could not delete message: ${errorMessage(e)}`);
    }
  }

  async moveMessage(row: number, target: string) {
    const m = this.find(row);
    const loc = this.locationOf(m);
    if (!loc || !m || target === loc.folder) return;
    const view = this.viewKey();
    const uid = m.uid;
    const removed = this.removeLocal(row);
    if (!removed) return;
    try {
      await api.moveMessages(loc.accountId, loc.folder, [uid], target);
      this.detailCache.delete(this.cacheKey(loc.accountId, loc.folder, uid));
      void this.refreshStatus(loc.accountId, [loc.folder, target]);
      const name = this.folders[loc.accountId]?.find((f) => f.path === target);
      toasts.success(`Moved to ${name ? (isInbox(name) ? "Inbox" : name.name) : target}`);
    } catch (e) {
      this.restoreLocal(view, removed);
      toasts.error(`Could not move message: ${errorMessage(e)}`);
    }
  }

  async saveAttachment(uid: number, index: number) {
    const loc = this.activeLocation;
    if (!loc) return;
    try {
      const path = await api.saveAttachment(loc.accountId, loc.folder, uid, index);
      if (path) toasts.success(`Saved to ${path}`);
    } catch (e) {
      toasts.error(`Could not save attachment: ${errorMessage(e)}`);
    }
  }

  // ---------- Compose ----------

  startCompose(mode: "new" | "reply" | "replyAll" | "forward") {
    if (this.compose) return;
    const account = this.activeAccount ?? this.currentAccount ?? this.accounts[0];
    if (!account) {
      this.addAccountOpen = true;
      return;
    }
    if (mode === "new") {
      this.compose = emptyDraft(account.id);
      return;
    }
    const detail = this.detail;
    if (!detail) return;
    this.compose =
      mode === "forward" ? forwardDraft(account, detail) : replyDraft(account, detail, mode === "replyAll");
  }

  // ---------- Signatures ----------

  /** Loads the saved signatures once; later calls reuse the result. */
  ensureSignatures(): Promise<void> {
    this.signaturesLoading ??= this.loadSignatures();
    return this.signaturesLoading;
  }

  async loadSignatures() {
    try {
      const data = await api.listSignatures();
      this.signatures = data.signatures;
      this.signatureDefaults = data.defaults;
    } catch (e) {
      this.signaturesLoading = null;
      toasts.error(`Could not load signatures: ${errorMessage(e)}`);
    }
  }

  defaultSignature(accountId: string): Signature | null {
    const id = this.signatureDefaults[accountId];
    return this.signatures.find((s) => s.id === id) ?? null;
  }

  async saveSignature(signature: Signature): Promise<Signature> {
    const saved = await api.saveSignature(signature);
    const i = this.signatures.findIndex((s) => s.id === saved.id);
    if (i >= 0) this.signatures[i] = saved;
    else this.signatures.push(saved);
    return saved;
  }

  async deleteSignature(id: string) {
    await api.deleteSignature(id);
    this.signatures = this.signatures.filter((s) => s.id !== id);
    for (const [accountId, signatureId] of Object.entries(this.signatureDefaults)) {
      if (signatureId === id) delete this.signatureDefaults[accountId];
    }
  }

  async setDefaultSignature(accountId: string, signatureId: string | null) {
    await api.setDefaultSignature(accountId, signatureId);
    if (signatureId) this.signatureDefaults[accountId] = signatureId;
    else delete this.signatureDefaults[accountId];
  }

  async send(
    draft: ComposeDraft,
    recipients: { to: string[]; cc: string[]; bcc: string[] },
    content: { html: string; text: string; attachments: { path: string }[]; forward: ForwardAttachments | null },
  ) {
    await api.sendMessage({
      accountId: draft.accountId,
      to: recipients.to,
      cc: recipients.cc,
      bcc: recipients.bcc,
      subject: draft.subject,
      body: content.text,
      html: content.html,
      inReplyTo: draft.inReplyTo,
      references: draft.references,
      attachments: content.attachments,
      forwardAttachments: content.forward ?? undefined,
    });
    toasts.success("Message sent");
    if ((draft.mode === "reply" || draft.mode === "replyAll") && this.detail) {
      const m = this.find(this.openUid);
      if (m) m.answered = true;
    }
  }
}

export const mail = new MailStore();
