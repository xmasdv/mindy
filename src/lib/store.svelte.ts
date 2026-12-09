// In-memory application state. Mail data never leaves memory (S4).
import { api, errorMessage, PAGE_SIZE } from "./api";
import { emptyDraft, forwardDraft, isInbox, replyDraft, type ComposeDraft } from "./format";
import { toasts } from "./toast.svelte";
import type { Account, Folder, ForwardAttachments, MessageDetail, MessageSummary, Signature } from "./types";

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

  get hasMore() {
    return !this.searchActive && this.messages.length < this.total;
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

  private sameLocation(loc: Location | null) {
    return !!loc && !!this.current && loc.accountId === this.current.accountId && loc.folder === this.current.folder;
  }

  // ---------- Accounts ----------

  async init() {
    await this.loadAccounts();
    void this.ensureSignatures();
    const first = this.accounts[0];
    if (first) await this.expandAndOpenInbox(first.id);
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
    delete this.expanded[accountId];
    for (const key of [...this.detailCache.keys()]) {
      if (key.startsWith(`${accountId}\u0000`)) this.detailCache.delete(key);
    }
    if (this.compose?.accountId === accountId) this.compose = null;
    delete this.signatureDefaults[accountId];
    if (this.current?.accountId === accountId) {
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
  }

  async selectFolder(accountId: string, folder: string) {
    this.current = { accountId, folder };
    this.searchActive = false;
    this.searchQuery = "";
    this.resetList();
    await this.loadList();
  }

  async loadList() {
    const loc = this.current;
    if (!loc) return;
    const token = ++this.listToken;
    this.listLoading = true;
    this.loadingMore = false;
    this.listError = null;
    try {
      const page = await api.listMessages(loc.accountId, loc.folder, 0, PAGE_SIZE);
      if (token !== this.listToken) return;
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
    const loc = this.current;
    if (!loc || this.loadingMore || this.listLoading || !this.hasMore) return;
    const token = this.listToken;
    const next = this.page + 1;
    this.loadingMore = true;
    try {
      const page = await api.listMessages(loc.accountId, loc.folder, next, PAGE_SIZE);
      if (token !== this.listToken) return;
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
    if (this.cursorUid !== null && !this.messages.some((m) => m.uid === this.cursorUid)) this.cursorUid = null;
  }

  find(uid: number | null) {
    return uid === null ? undefined : this.messages.find((m) => m.uid === uid);
  }

  moveCursor(delta: number) {
    if (!this.messages.length) return;
    const i = this.messages.findIndex((m) => m.uid === this.cursorUid);
    const next = i < 0 ? (delta > 0 ? 0 : this.messages.length - 1) : Math.min(this.messages.length - 1, Math.max(0, i + delta));
    this.cursorUid = this.messages[next].uid;
    if (next >= this.messages.length - 5) void this.loadMore();
  }

  // ---------- Reader ----------

  closeReader() {
    this.detailToken++;
    this.openUid = null;
    this.detail = null;
    this.detailError = null;
    this.detailLoading = false;
  }

  async open(uid: number) {
    const loc = this.current;
    if (!loc) return;
    this.cursorUid = uid;
    this.openUid = uid;
    this.detailError = null;
    const token = ++this.detailToken;
    const summary = this.find(uid);
    const wasUnread = summary ? !summary.seen : false;
    if (summary) summary.seen = true; // optimistic: get_message marks read

    const key = this.cacheKey(loc.accountId, loc.folder, uid);
    const cached = this.detailCache.get(key);
    if (cached) {
      this.detail = cached;
      this.detailLoading = false;
      // Opening again must still mark it read on the server if it was marked unread meanwhile.
      if (wasUnread) {
        api.setFlag(loc.accountId, loc.folder, [uid], "seen", true).catch((e) => {
          const m = this.sameLocation(loc) ? this.find(uid) : undefined;
          if (m) m.seen = false;
          toasts.error(`Could not mark as read: ${errorMessage(e)}`);
        });
      }
      return;
    }

    this.detail = null;
    this.detailLoading = true;
    try {
      const detail = await api.getMessage(loc.accountId, loc.folder, uid);
      this.detailCache.set(key, detail);
      if (token !== this.detailToken) return;
      this.detail = detail;
    } catch (e) {
      const m = this.sameLocation(loc) ? this.find(uid) : undefined;
      if (m && wasUnread) m.seen = false;
      if (token !== this.detailToken) return;
      this.detailError = errorMessage(e);
    } finally {
      if (token === this.detailToken) this.detailLoading = false;
    }
  }

  /** Re-fetches the open message with remote images shown (this message only). */
  async showRemoteImages() {
    const loc = this.current;
    const uid = this.openUid;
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

  async setSeen(uid: number, seen: boolean) {
    const loc = this.current;
    const m = this.find(uid);
    if (!loc || !m) return;
    const before = m.seen;
    m.seen = seen;
    try {
      await api.setFlag(loc.accountId, loc.folder, [uid], "seen", seen);
      if (!seen && this.openUid === uid) this.closeReader();
    } catch (e) {
      const again = this.sameLocation(loc) ? this.find(uid) : undefined;
      if (again) again.seen = before;
      toasts.error(`Could not mark as ${seen ? "read" : "unread"}: ${errorMessage(e)}`);
    }
  }

  async toggleFlag(uid: number) {
    const loc = this.current;
    const m = this.find(uid);
    if (!loc || !m) return;
    const next = !m.flagged;
    m.flagged = next;
    try {
      await api.setFlag(loc.accountId, loc.folder, [uid], "flagged", next);
    } catch (e) {
      const again = this.sameLocation(loc) ? this.find(uid) : undefined;
      if (again) again.flagged = !next;
      toasts.error(`Could not ${next ? "flag" : "unflag"} message: ${errorMessage(e)}`);
    }
  }

  private removeLocal(uid: number) {
    const i = this.messages.findIndex((m) => m.uid === uid);
    if (i < 0) return null;
    const message = this.messages[i];
    this.messages.splice(i, 1);
    this.total = Math.max(0, this.total - 1);
    if (this.openUid === uid) this.closeReader();
    if (this.cursorUid === uid) this.cursorUid = this.messages[Math.min(i, this.messages.length - 1)]?.uid ?? null;
    return { message: $state.snapshot(message) as MessageSummary, index: i };
  }

  private restoreLocal(loc: Location, removed: { message: MessageSummary; index: number }) {
    if (!this.sameLocation(loc) || this.messages.some((m) => m.uid === removed.message.uid)) return;
    this.messages.splice(Math.min(removed.index, this.messages.length), 0, removed.message);
    this.total += 1;
  }

  async deleteMessage(uid: number) {
    const loc = this.current;
    if (!loc) return;
    const removed = this.removeLocal(uid);
    if (!removed) return;
    try {
      await api.deleteMessages(loc.accountId, loc.folder, [uid]);
      this.detailCache.delete(this.cacheKey(loc.accountId, loc.folder, uid));
      const inTrash = this.currentFolder?.role === "trash";
      toasts.success(inTrash ? "Message deleted permanently" : "Moved to Trash");
    } catch (e) {
      this.restoreLocal(loc, removed);
      toasts.error(`Could not delete message: ${errorMessage(e)}`);
    }
  }

  async moveMessage(uid: number, target: string) {
    const loc = this.current;
    if (!loc || target === loc.folder) return;
    const removed = this.removeLocal(uid);
    if (!removed) return;
    try {
      await api.moveMessages(loc.accountId, loc.folder, [uid], target);
      this.detailCache.delete(this.cacheKey(loc.accountId, loc.folder, uid));
      const name = this.folders[loc.accountId]?.find((f) => f.path === target);
      toasts.success(`Moved to ${name ? (isInbox(name) ? "Inbox" : name.name) : target}`);
    } catch (e) {
      this.restoreLocal(loc, removed);
      toasts.error(`Could not move message: ${errorMessage(e)}`);
    }
  }

  async saveAttachment(uid: number, index: number) {
    const loc = this.current;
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
    const account = this.currentAccount ?? this.accounts[0];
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
      const m = this.find(this.detail.uid);
      if (m) m.answered = true;
    }
  }
}

export const mail = new MailStore();
