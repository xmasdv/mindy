// Application state, held in memory. The only mail data on disk is the backend's
// encrypted header index (sender, subject, date, flags, preview), shown first
// while the server answers; it can be switched off and erased in Settings.
import { api, errorMessage, onMailEvents, PAGE_SIZE } from "./api";
import { selectRow } from "./selection";
import { movePath } from "./drag-move";
import { actionRows, clampSeconds, deleteSummary, filterMessages, parseReading, type FilterableMessage, type QuickFilter, type ReadingSettings } from "./list-actions";
import { resumedDraft } from "./drafts";
import { hasCriteria } from "./search-all";
import { emptyDraft, folderLabel, forwardDraft, isInbox, replyDraft, type ComposeDraft } from "./format";
import { crossMoveProgress, crossMoveSummary, tallyResults, targetLabel, emptyTally } from "./move-targets";
import { inOrder } from "./accounts-settings";
import { deleteToastText, isConfirmPermanent, isStaleFolder, needsPermanentConfirm, resolveOutcome } from "./delete-confirm";
import { spamToastText } from "./spam";
import { toasts } from "./toast.svelte";
import { SIGNATURE_UNDO_SECONDS } from "./signatures";
import { OPEN_PROGRESS_BYTES } from "./attachment-open";
import { tr } from "#lib/locale.svelte";
import { BADGE_KEY, createBadgeSync, parseBadgeSetting } from "./taskbar-badge";
import { folderForRole, RolePromptCancelled, withRolePrompt } from "./special-folders";
import type { SpecialFolders, SpecialRole } from "./types";
import type {
  Account,
  Address,
  Folder,
  FolderStatus,
  ForwardAttachments,
  MessageDetail,
  MessageSummary,
  MoveResult,
  OptimizeSummary,
  Signature,
  SavedSignature,
  SignatureDefaultKind,
  UnifiedCursor,
  UnifiedFailure,
  SearchFilters,
  SearchScope,
  CachedPage,
  DraftRef,
  WatcherStatusEvent,
} from "./types";
import { applyWatcherStatus } from "./types";

/** Messages of one folder of one account, as the list resolved them (UIDs only mean something there). */
interface DeleteGroup { accountId: string; folder: string; uids: number[]; rows: number[]; validity: number | null }

export type UnifiedView = "all" | "unseen" | "flagged" | "search";

/** A dragged row as it was when the drag began. */
interface DragIdentity {
  accountId: string;
  folder: string;
  uid: number;
  validity: number | null;
  cached: boolean;
}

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

const READING_KEY = "mindy.ui.reading";

function loadTaskbarBadge(): boolean {
  try {
    return parseBadgeSetting(localStorage.getItem(BADGE_KEY));
  } catch {
    return true;
  }
}

function loadReading(): ReadingSettings {
  try {
    return parseReading(localStorage.getItem(READING_KEY));
  } catch {
    return parseReading(null);
  }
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
  /** Where the open message lives (differs per row in the unified list). */
  openLoc = $state<Location | null>(null);

  /** Unread counts from IMAP STATUS: account id -> folder path -> status. */
  status = $state<Record<string, Record<string, FolderStatus>>>({});
  notificationsEnabled = $state(true);
  notificationSound = $state(true);
  /** Accounts whose background mail watcher is failing, with the error. */
  watcherErrors = $state<Record<string, string>>({});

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

  /** Quick filter over the loaded list only (client-side); reset whenever the folder changes. */
  quickFilter = $state<QuickFilter>("all");

  /** "Mark as read" preference (a UI setting, kept in localStorage like the theme). */
  reading = $state<ReadingSettings>(loadReading());
  private readTimer: ReturnType<typeof setTimeout> | undefined;

  /** Show the unread total on the taskbar icon (a UI setting kept in localStorage). */
  taskbarBadge = $state(loadTaskbarBadge());
  private badgeSync = createBadgeSync((count) => api.setTaskbarBadge(count));

  /** Pushes the unified unread total to the taskbar badge (debounced; call after counts or the setting change). */
  syncTaskbarBadge() {
    this.badgeSync.update(this.unifiedUnseen, this.taskbarBadge);
  }

  selectedRows = $state<number[]>([]);
  selectionAnchor = $state<number | null>(null);
  batchBusy = $state(false);
  /** The "Carpetas especiales" dialog: opened by the user, or to ask for a role an action needs. */
  specialDialog = $state<{ accountId: string; focus: SpecialRole | null; asking: boolean; resolve: ((saved: boolean) => void) | null } | null>(null);
  specialBusy = $state(false);
  dragRows = $state<number[]>([]);
  /** The valid sidebar folder under the cursor while dragging (highlighted by the folder tree). */
  dragHover = $state<{ accountId: string; folder: string } | null>(null);
  private pointerMove: { row: number; pointerId: number; x: number; y: number; dragging: boolean; snapshot: DragIdentity[]; pressed: number[] } | null = null;

  cursorUid = $state<number | null>(null);
  openUid = $state<number | null>(null);
  detail = $state<MessageDetail | null>(null);
  detailLoading = $state(false);
  detailError = $state<string | null>(null);

  trustedSenders = $state<string[]>([]);

  compose = $state<ComposeDraft | null>(null);
  /** The open composer is the inline one in the reader (replies and forwards) rather than the modal. */
  composeInline = $state(false);
  /** Registered by the inline composer: saves its draft and closes it; false when it must stay open. */
  inlineCloser: (() => Promise<boolean>) | null = null;
  addAccountOpen = $state(false);
  settingsOpen = $state(false);

  /** Saved signatures and the default signature id per account id (settings, not mail). */
  signatures = $state<Signature[]>([]);
  signatureDefaults = $state<Record<string, string>>({});
  /** Default signature id per account id for replies and forwards. */
  signatureReplyDefaults = $state<Record<string, string>>({});
  private signaturesLoading: Promise<void> | null = null;

  /** In-memory only; cleared when the app closes. */
  private detailCache = new Map<string, MessageDetail>();
  private listToken = 0;
  /** UIDVALIDITY of the folder list on screen, sent back when opening a message. */
  private listValidity: number | null = null;
  /** Bumped on every list replacement: an optimistic rollback only runs on the very list it was made on. */
  private listRevision = 0;
  /** UIDVALIDITY of the folder list on screen (for the notification buttons). */
  get loadedValidity(): number | null {
    return this.listValidity;
  }

  /** A notification button (Reply / Flag / Delete) that could not run: the app's usual error toast. */
  reportToastError(action: string, message: string) {
    const [en, es] = action === "delete" ? ["delete the message", "eliminar el mensaje"] : action === "flag" ? ["flag the message", "destacar el mensaje"] : ["reply to the message", "responder al mensaje"];
    toasts.error(tr(`Could not ${en} from the notification: ${message}`, `No se pudo ${es} desde la notificación: ${message}`));
  }
  /** Why the server list could not replace the cached rows on screen (shown with a Retry). */
  syncError = $state<string | null>(null);
  private detailToken = 0;
  private unifiedCursor: UnifiedCursor | null = null;
  private rowIds = new Map<string, number>();
  private nextRowId = 1;
  private unlistenMail: (() => void) | null = null;
  private refreshTimer: ReturnType<typeof setTimeout> | undefined;

  /** The list is on screen but the server has not confirmed it yet ("Sincronizando…"). */
  get syncing() {
    return this.listLoading && this.messages.length > 0 && !this.searchActive;
  }

  /** Rows from the local index that the server list has not replaced yet: display-only. */
  get displayOnly() {
    return this.messages.some((m) => m.cached);
  }

  /** The open message's row is a cached (display-only) one: reader actions must refuse. */
  private get openIsCached() {
    return !!this.find(this.openUid)?.cached;
  }

  /**
   * Drops selection and drag state that points at rows which were display-only
   * (or at a folder generation that is gone), so it never transfers to live rows.
   */
  private dropStaleSelection(rows: Set<number> | "all") {
    const stale = (id: number) => rows === "all" || rows.has(id);
    this.selectedRows = this.selectedRows.filter((id) => !stale(id));
    if (this.selectionAnchor !== null && stale(this.selectionAnchor)) this.selectionAnchor = null;
    if (this.cursorUid !== null && stale(this.cursorUid)) this.cursorUid = null;
    this.cancelPointerMove();
  }

  get hasMore() {
    if (this.searchActive) return false;
    if (!this.unified && this.displayOnly) return false;
    return this.unified ? this.unifiedCursor !== null : this.messages.length < this.total;
  }

  /** The loaded messages after the quick filter; the open message stays so it does not vanish when read. */
  get visibleMessages(): MessageSummary[] {
    return filterMessages(this.messages, this.quickFilter, (m) => this.openUid !== null && this.rowId(m) === this.openUid);
  }

  setQuickFilter(filter: QuickFilter) {
    this.quickFilter = filter;
    const visible = new Set(this.visibleMessages.map((m) => this.rowId(m)));
    this.selectedRows = this.selectedRows.filter((id) => visible.has(id));
    if (this.selectionAnchor !== null && !visible.has(this.selectionAnchor)) this.selectionAnchor = null;
    if (this.cursorUid !== null && !visible.has(this.cursorUid)) this.cursorUid = null;
  }

  selectAllVisible() {
    const rows = this.visibleMessages.map((m) => this.rowId(m));
    this.selectedRows = rows;
    this.selectionAnchor = rows[0] ?? null;
  }

  clearSelection() {
    this.selectedRows = [];
    this.selectionAnchor = null;
  }

  setTaskbarBadge(enabled: boolean) {
    this.taskbarBadge = enabled;
    this.syncTaskbarBadge();
    try {
      localStorage.setItem(BADGE_KEY, String(enabled));
    } catch {
      /* storage unavailable */
    }
  }

  setReading(next: Partial<ReadingSettings>) {
    this.reading = { mode: next.mode ?? this.reading.mode, seconds: clampSeconds(next.seconds ?? this.reading.seconds) };
    try {
      localStorage.setItem(READING_KEY, JSON.stringify(this.reading));
    } catch {
      /* storage unavailable */
    }
    if (this.reading.mode !== "delay") clearTimeout(this.readTimer);
  }

  /** The location messages are read from: the open message's in the unified list. */
  get activeLocation(): Location | null {
    return this.unified ? this.openLoc : this.current;
  }

  get activeAccount(): Account | null {
    return this.accounts.find((a) => a.id === this.activeLocation?.accountId) ?? null;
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
    if (this.unified) return `unified:${this.unifiedView}`;
    // Folder search is another list than the folder itself.
    return this.current ? `${this.current.accountId}\u0000${this.current.folder}${this.searchActive ? "\u0000search" : ""}` : "";
  }

  /** Row ids (of `before`) whose account, folder and UID are listed again under a different generation. */
  private regeneratedRows(before: MessageSummary[], after: MessageSummary[]): Set<number> {
    const key = (m: MessageSummary) => `${m.accountId}\u0000${m.folder}\u0000${m.uid}`;
    const now = new Map(after.map((m) => [key(m), m.uidValidity ?? null]));
    return new Set(before.filter((m) => now.has(key(m)) && now.get(key(m)) !== (m.uidValidity ?? null)).map((m) => this.rowId(m)));
  }

  private tagRows(list: MessageSummary[]): MessageSummary[] {
    return list.map((m) => {
      // The generation is part of the identity: the same UID after a UIDVALIDITY change is another message.
      const key = `${m.accountId}\u0000${m.folder}\u0000${m.uid}\u0000${m.uidValidity ?? ""}`;
      const base = `${m.accountId}\u0000${m.folder}\u0000${m.uid}`;
      // A row that does not report its generation keeps the id the same message already had.
      let rowId = this.rowIds.get(key) ?? (m.uidValidity == null ? this.rowIds.get(base) : undefined);
      if (rowId === undefined) {
        rowId = this.nextRowId++;
        this.rowIds.set(key, rowId);
      }
      this.rowIds.set(base, rowId);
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

  /** The generation a row's UID was listed under (unified rows carry their own), or null when unknown. */
  private rowGeneration(m: MessageSummary | undefined): number | null {
    return m ? m.uidValidity ?? (m.accountId ? null : this.listValidity) : null;
  }

  /** Reader bodies are cached per account, folder, UID and generation: the same UID of another generation is another message. */
  private cacheKey(accountId: string, folder: string, uid: number, validity: number | null) {
    return `${accountId}\u0000${folder}\u0000${uid}\u0000${validity}`;
  }

  /** Forgets the cached bodies of a UID, whatever generation they were fetched under. */
  private dropDetail(accountId: string, folder: string, uid: number) {
    const prefix = `${accountId}\u0000${folder}\u0000${uid}\u0000`;
    for (const key of [...this.detailCache.keys()]) if (key.startsWith(prefix)) this.detailCache.delete(key);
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
    void api.getNotificationSound().then(
      (enabled) => (this.notificationSound = enabled),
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
      this.syncTaskbarBadge();
    } catch {
      /* the next event or refresh tries again */
    }
  }

  async setNotificationSound(enabled: boolean) {
    const before = this.notificationSound;
    this.notificationSound = enabled;
    try {
      await api.setNotificationSound(enabled);
    } catch (e) {
      this.notificationSound = before;
      toasts.error(tr(`Could not change the notification sound: ${errorMessage(e)}`, `No se pudo cambiar el sonido de las notificaciones: ${errorMessage(e)}`));
    }
  }

  /** Changes how often one account checks for new mail; the backend restarts its watcher. */
  async setCheckInterval(accountId: string, minutes: number | null) {
    const account = this.accounts.find((a) => a.id === accountId);
    if (!account) return;
    const before = account.checkMinutes ?? null;
    account.checkMinutes = minutes;
    try {
      await api.setCheckInterval(accountId, minutes);
    } catch (e) {
      account.checkMinutes = before;
      toasts.error(tr(`Could not change how often mail is checked: ${errorMessage(e)}`, `No se pudo cambiar cada cuánto se busca correo: ${errorMessage(e)}`));
    }
  }

  async setNotifications(enabled: boolean) {
    const before = this.notificationsEnabled;
    this.notificationsEnabled = enabled;
    try {
      await api.setNotificationsEnabled(enabled);
    } catch (e) {
      this.notificationsEnabled = before;
      toasts.error(tr(`Could not change notifications: ${errorMessage(e)}`, `No se pudieron cambiar las notificaciones: ${errorMessage(e)}`));
    }
  }

  private async startMailEvents() {
    if (this.unlistenMail) return;
    this.unlistenMail = await onMailEvents({
      changed: (e) => this.mailChanged(e.accountId, e.folder),
      fresh: (e) => void this.refreshStatus(e.accountId),
      status: (e) => this.watcherStatus(e),
    });
  }

  /** A watcher connected or failed; failures show as a warning on the account. */
  watcherStatus(event: WatcherStatusEvent) {
    this.watcherErrors = applyWatcherStatus(this.watcherErrors, event);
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
      this.dropJunkImageDetails(accountId);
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

  /**
   * A body fetched with remote images allowed must not outlive its folder becoming Junk
   * (a changed mapping or a refreshed list): drop it, and refetch it if it is the open one.
   */
  private dropJunkImageDetails(accountId: string) {
    let reopen = false;
    for (const [key, detail] of [...this.detailCache]) {
      const [id, folder] = key.split("\u0000");
      if (id !== accountId || detail.remoteImages !== "shown" || this.folderRole(id, folder) !== "junk") continue;
      this.detailCache.delete(key);
      const loc = this.activeLocation;
      if (this.detail && loc && key.startsWith(`${loc.accountId}\u0000${loc.folder}\u0000${this.detail.uid}\u0000`)) reopen = true;
    }
    if (reopen && this.openUid !== null) {
      this.detail = null;
      void this.open(this.openUid);
    }
  }

  openSpecialFolders(accountId: string, focus: SpecialRole | null = null) {
    this.closeSpecialFolders(false);
    this.specialDialog = { accountId, focus, asking: false, resolve: null };
  }

  /** Asks which folder is `role`; true once the user saved a choice, false when cancelled. */
  askForRole(accountId: string, role: SpecialRole): Promise<boolean> {
    this.closeSpecialFolders(false);
    return new Promise((resolve) => {
      this.specialDialog = { accountId, focus: role, asking: true, resolve };
    });
  }

  closeSpecialFolders(saved: boolean) {
    const dialog = this.specialDialog;
    this.specialDialog = null;
    dialog?.resolve?.(saved);
  }

  /** Saves an account's manual special-folder mapping and refreshes its folders (their roles change). */
  async saveSpecialFolders(accountId: string, mapping: SpecialFolders) {
    await api.setSpecialFolders(accountId, mapping);
    const account = this.accounts.find((a) => a.id === accountId);
    if (account) account.specialFolders = { ...mapping };
    await this.loadFolders(accountId);
  }

  /** Runs an account action; if a special folder is unresolved, asks the user and retries once. */
  withRole<T>(accountId: string, run: () => Promise<T>): Promise<T> {
    return withRolePrompt(run, (role) => this.askForRole(accountId, role));
  }

  /**
   * Before an action that needs `role`: true when the account has that folder,
   * or the user just chose it; false when they cancelled. Folders that cannot be
   * loaded (or, with `load` false, are not loaded yet) do not block: the action
   * itself then reports the unresolved role and the user is asked then.
   */
  async ensureRole(accountId: string, role: SpecialRole, load = true): Promise<boolean> {
    if (load && !this.folders[accountId]) await this.loadFolders(accountId);
    const folders = this.folders[accountId];
    if (!folders || folderForRole(folders, role)) return true;
    return this.askForRole(accountId, role);
  }

  async createFolder(accountId: string, name: string) {
    await api.createFolder(accountId, name);
    await this.loadFolders(accountId);
  }

  private clearChangedFolder(accountId: string, folder: string, delimiter: string | null) {
    const inTree = (path: string) => path === folder || (!!delimiter && path.startsWith(folder + delimiter));
    for (const key of this.detailCache.keys()) {
      const [id, path] = key.split("\u0000");
      if (id === accountId && inTree(path)) this.detailCache.delete(key);
    }
    if (!this.unified && this.current?.accountId === accountId && inTree(this.current.folder)) {
      this.pendingState = null; // a pending permanent-delete prompt belongs to the list it came from
      this.current = null;
      this.searchActive = false;
      this.searchQuery = "";
      this.resetList();
    }
  }

  async renameFolder(accountId: string, folder: string, name: string) {
    const delimiter = this.folders[accountId]?.find((f) => f.path === folder)?.delimiter ?? null;
    await api.renameFolder(accountId, folder, name);
    this.clearChangedFolder(accountId, folder, delimiter);
    await this.loadFolders(accountId);
  }

  async deleteFolder(accountId: string, folder: string) {
    const delimiter = this.folders[accountId]?.find((f) => f.path === folder)?.delimiter ?? null;
    await api.deleteFolder(accountId, folder);
    this.clearChangedFolder(accountId, folder, delimiter);
    await this.loadFolders(accountId);
  }

  async moveFolder(accountId: string, folder: string, parent: string | null) {
    const delimiter = this.folders[accountId]?.find((f) => f.path === folder)?.delimiter ?? null;
    await api.moveFolder(accountId, folder, parent);
    this.clearChangedFolder(accountId, folder, delimiter);
    await this.loadFolders(accountId);
  }

  async emptyFolder(accountId: string, folder: string, uidValidity: number): Promise<number> {
    const count = await api.emptyFolder(accountId, folder, uidValidity);
    this.dropFolderCache(accountId, folder);
    await this.refreshStatus(accountId, [folder]);
    if (!this.unified && this.current?.accountId === accountId && this.current.folder === folder) await this.selectFolder(accountId, folder);
    return count;
  }

  async markFolderRead(accountId: string, folder: string): Promise<number> {
    const count = await api.markFolderRead(accountId, folder);
    await this.refreshStatus(accountId, [folder]);
    if (!this.unified && this.current?.accountId === accountId && this.current.folder === folder) await this.selectFolder(accountId, folder);
    return count;
  }

  private dropFolderCache(accountId: string, folder: string) {
    for (const key of this.detailCache.keys()) {
      const [id, path] = key.split("\u0000");
      if (id === accountId && path === folder) this.detailCache.delete(key);
    }
  }

  toggleAccount(accountId: string) {
    const open = !this.expanded[accountId];
    this.expanded[accountId] = open;
    if (open && !this.folders[accountId] && !this.foldersLoading[accountId]) void this.loadFolders(accountId);
  }

  async accountAdded(account: Account) {
    if (!this.accounts.some((a) => a.id === account.id)) this.accounts.push(account);
    toasts.success(tr(`Added ${account.email}`, `Se agregó ${account.email}`));
    await this.expandAndOpenInbox(account.id);
  }

  /** Replaces the accounts with a saved edit (name, servers) without touching the order. */
  accountUpdated(account: Account) {
    this.accounts = this.accounts.map((a) => (a.id === account.id ? account : a));
  }

  /** Saves a new account order; the sidebar, unified lists and pickers follow `this.accounts`. */
  async reorderAccounts(ids: string[]) {
    const saved = await api.reorderAccounts(ids);
    this.accounts = inOrder(this.accounts, saved.map((a) => a.id));
  }

  async removeAccount(accountId: string) {
    const account = this.accounts.find((a) => a.id === accountId);
    try {
      await api.removeAccount(accountId);
    } catch (e) {
      // The account may be gone even though its local index file could not be deleted.
      await this.loadAccounts();
      if (this.accounts.some((a) => a.id === accountId)) {
        toasts.error(tr(`Could not remove account: ${errorMessage(e)}`, `No se pudo eliminar la cuenta: ${errorMessage(e)}`));
        return;
      }
      toasts.error(tr(`${errorMessage(e)}`, `La cuenta se eliminó, pero no se pudo borrar su índice local de cabeceras; se reintentará al iniciar. (${errorMessage(e)})`));
    }
    this.accounts = this.accounts.filter((a) => a.id !== accountId);
    delete this.folders[accountId];
    delete this.recipientMemory[accountId];
    delete this.status[accountId];
    this.syncTaskbarBadge();
    delete this.expanded[accountId];
    for (const key of [...this.detailCache.keys()]) {
      if (key.startsWith(`${accountId}\u0000`)) this.detailCache.delete(key);
    }
    if (this.compose?.accountId === accountId) this.compose = null;
    delete this.signatureDefaults[accountId];
    delete this.signatureReplyDefaults[accountId];
    if (this.unified) {
      if (this.accounts.length >= 2) await this.selectUnified(this.unifiedView);
      else {
        const next = this.accounts[0];
        if (next) await this.expandAndOpenInbox(next.id);
        else {
          this.unified = false;
          this.resetList();
        }
      }
    } else if (this.current?.accountId === accountId) {
      this.pendingState = null; // a pending permanent-delete prompt belongs to the list it came from
      this.current = null;
      this.resetList();
      const next = this.accounts[0];
      if (next) await this.expandAndOpenInbox(next.id);
    }
    if (account) toasts.success(tr(`Removed ${account.email}`, `Se eliminó ${account.email}`));
  }

  // ---------- Message list ----------

  private resetList() {
    this.listToken++;
    this.selectedRows = [];
    this.selectionAnchor = null;
    this.quickFilter = "all";
    this.cancelPointerMove();
    this.listRevision++;
    this.messages = [];
    this.total = 0;
    this.page = 0;
    this.listError = null;
    this.listLoading = false;
    this.loadingMore = false;
    this.syncError = null;
    this.listValidity = null;
    this.closeReader();
    this.cursorUid = null;
    this.unifiedCursor = null;
    this.unifiedFailures = [];
  }

  /** Searches every account at once and shows the hits as the virtual "Search results" view. */
  async searchAll(query: string, filters: SearchFilters, scope: SearchScope): Promise<void> {
    const q = query.trim();
    if (!hasCriteria(q, filters)) return this.selectUnified("all");
    this.unified = true;
    this.unifiedView = "search";
    this.allSearch = { query: q, filters: { ...filters }, scope };
    this.pendingState = null; // a pending permanent-delete prompt belongs to the list it came from
    this.current = null;
    this.resetList();
    this.searchActive = true;
    this.searchQuery = q;
    await this.loadList();
  }

  async selectUnified(view: UnifiedView = "all"): Promise<void> {
    if (view === "search") {
      const again = this.allSearch;
      if (again) return this.searchAll(again.query, again.filters, again.scope);
      view = "all";
    }
    this.allSearch = null;
    this.unified = true;
    this.unifiedView = view;
    this.pendingState = null; // a pending permanent-delete prompt belongs to the list it came from
    this.current = null;
    this.searchActive = false;
    this.searchQuery = "";
    this.resetList();
    for (const account of this.accounts) void this.refreshStatus(account.id);
    await this.loadList(true);
  }

  async selectFolder(accountId: string, folder: string) {
    this.unified = false;
    this.pendingState = null; // a pending permanent-delete prompt belongs to the list it came from
    this.current = { accountId, folder };
    this.searchActive = false;
    this.searchQuery = "";
    this.resetList();
    await this.loadList(true);
  }

  /** Cached rows as display-only list rows (the index keeps no recipients or size). */
  private cachedRows(page: CachedPage | null, extra: Partial<MessageSummary> = {}): MessageSummary[] {
    return (page?.messages ?? []).map((r): MessageSummary => ({ to: [], size: 0, uidValidity: page?.uidValidity, ...r, ...extra, cached: true }));
  }

  /** Whether cached rows may replace an empty list: the server has not answered, or it failed first. */
  private cacheMayShow(token: number) {
    return token === this.listToken && !this.messages.length && (this.listLoading || this.listError !== null);
  }

  private adoptCached(rows: MessageSummary[]) {
    this.listRevision++;
    this.messages = rows;
    this.total = rows.length;
    this.page = 0;
    if (this.listError !== null) {
      // The server failed before the cache arrived: keep the rows and show the error with them.
      this.syncError = this.listError;
      this.listError = null;
    }
  }

  /** Shows a folder's locally cached headers while the server answers (or after it failed first). */
  private async showCachedFolder(token: number, loc: Location) {
    try {
      const rows = this.cachedRows(await api.cachedMessages(loc.accountId, loc.folder));
      if (!rows.length || !this.cacheMayShow(token)) return;
      this.adoptCached(rows.slice(0, PAGE_SIZE).sort(byNewest));
    } catch {
      /* the index is only a head start */
    }
  }

  /** Cached INBOX rows of the given accounts, filtered like the open unified view. */
  private async cachedInboxes(accountIds: string[], view: UnifiedView): Promise<MessageSummary[]> {
    const lists = await Promise.all(
      accountIds.map((id) =>
        api.cachedMessages(id, "INBOX").then(
          (page) => this.cachedRows(page, { accountId: id, folder: "INBOX" }),
          () => [] as MessageSummary[],
        ),
      ),
    );
    const rows = lists.flat();
    if (view === "unseen") return rows.filter((m) => !m.seen);
    if (view === "flagged") return rows.filter((m) => m.flagged);
    return rows;
  }

  private async showCachedUnified(token: number) {
    const rows = await this.cachedInboxes(this.accounts.map((a) => a.id), this.unifiedView);
    if (!rows.length || !this.cacheMayShow(token)) return;
    this.adoptCached(this.tagRows(rows.sort(byNewest).slice(0, PAGE_SIZE)));
  }

  private async loadUnified(showCached = false) {
    const token = ++this.listToken;
    this.listLoading = true;
    this.loadingMore = false;
    this.listError = null;
    this.syncError = null;
    const searching = this.unifiedView === "search" ? this.allSearch : null;
    if (showCached && !searching) void this.showCachedUnified(token);
    try {
      const view = this.unifiedView;
      // Search results are never mixed with cached headers: they only show what the server just matched.
      const page = searching
        ? await api.searchAll(searching.query, searching.filters, searching.scope)
        : view === "unseen" || view === "flagged"
          ? await api.searchUnified(view)
          : await api.listUnifiedInbox(null);
      if (token !== this.listToken) return;
      for (const message of page.messages) if (message.accountId) this.rememberRecipients(message.accountId, [message]);
      // An account that failed keeps its cached rows (display-only) instead of vanishing from the list.
      const failed = page.failures.map((f) => f.accountId);
      const stale = failed.length && !searching ? await this.cachedInboxes(failed, this.unifiedView) : [];
      if (token !== this.listToken) return;
      const wasCached = new Set(this.messages.filter((m) => m.cached).map((m) => this.rowId(m)));
      const before = this.messages;
      this.listRevision++;
      this.messages = this.tagRows([...page.messages, ...stale].sort(byNewest));
      this.checkGesture();
      if (wasCached.size) this.dropStaleSelection(wasCached);
      // The same UID under another generation is another message: selection, cursor and reader must not carry over.
      const regenerated = this.regeneratedRows(before, this.messages);
      if (regenerated.size) {
        this.dropStaleSelection(regenerated);
        if (this.openUid !== null && regenerated.has(this.openUid)) this.closeReader();
      }
      // A message that was open live but is only cached now (its account failed) must not stay readable.
      if (this.openUid !== null && this.openIsCached) this.closeReader();
      this.syncError = null;
      this.total = page.total;
      this.page = 0;
      this.unifiedCursor = page.cursor;
      this.unifiedFailures = page.failures;
      this.keepCursorValid();
    } catch (e) {
      if (token !== this.listToken) return;
      this.reportListError(e);
    } finally {
      if (token === this.listToken) this.listLoading = false;
    }
  }

  /** A failed refresh keeps the cached list on screen (offline); otherwise it shows the error state. */
  private reportListError(e: unknown) {
    if (this.displayOnly) {
      this.syncError = errorMessage(e);
    } else {
      this.listError = errorMessage(e);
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
      // Rows of another generation of a folder already shown mean its UIDs changed meaning: reload instead of mixing them.
      const gen = (m: MessageSummary) => (m.uidValidity ?? null);
      const mixed = fresh.some((f) => gen(f) !== null && this.messages.some((m) => !m.cached && m.accountId === f.accountId && m.folder === f.folder && gen(m) !== null && gen(m) !== gen(f)));
      if (mixed) {
        this.loadingMore = false;
        this.cancelPointerMove();
        await this.loadList();
        return;
      }
      const known = new Map(this.messages.map((m) => [this.rowId(m), m]));
      // An account that recovered returns live rows for UIDs shown from the cache: swap them in place.
      const live = new Map(fresh.filter((m) => known.get(this.rowId(m))?.cached).map((m) => [this.rowId(m), m]));
      const added = fresh.filter((m) => !known.has(this.rowId(m)));
      this.messages = [...this.messages.map((m) => live.get(this.rowId(m)) ?? m), ...added];
      this.checkGesture();
      if (live.size) this.dropStaleSelection(new Set(live.keys()));
      this.total = page.total;
      this.unifiedFailures = page.failures;
      // Guard against an endless loop if nothing new came back.
      this.unifiedCursor = added.length || live.size ? page.cursor : null;
    } catch (e) {
      if (token === this.listToken) toasts.error(tr(`Could not load more messages: ${errorMessage(e)}`, `No se pudieron cargar más mensajes: ${errorMessage(e)}`));
    } finally {
      if (token === this.listToken) this.loadingMore = false;
    }
  }

  async loadList(showCached = false) {
    if (this.unified) return this.loadUnified(showCached);
    const loc = this.current;
    if (!loc) return;
    const token = ++this.listToken;
    this.listLoading = true;
    this.loadingMore = false;
    this.listError = null;
    this.syncError = null;
    if (showCached) void this.showCachedFolder(token, loc);
    try {
      const page = await api.listMessages(loc.accountId, loc.folder, 0, PAGE_SIZE);
      if (token !== this.listToken) return;
      this.syncError = null;
      const newValidity = page.uidValidity ?? null;
      const previousValidity = this.listValidity;
      const wasCached = new Set(this.messages.filter((m) => m.cached).map((m) => this.rowId(m)));
      this.listValidity = newValidity;
      this.rememberRecipients(loc.accountId, page.messages);
      this.listRevision++;
      this.messages = [...page.messages].sort(byNewest);
      this.checkGesture();
      // UIDs of another folder generation (or of cached rows) mean other messages: nothing carries over.
      this.folderListReplaced(previousValidity, newValidity);
      if (wasCached.size) this.dropStaleSelection(wasCached);
      this.total = page.total;
      this.page = 0;
      if (this.searchActive) this.pendingState = null; // leaving folder search: another list
      this.searchActive = false;
      this.keepCursorValid();
    } catch (e) {
      if (token !== this.listToken) return;
      this.reportListError(e);
    } finally {
      if (token === this.listToken) this.listLoading = false;
    }
  }

  async loadMore() {
    if (this.unified) return this.loadMoreUnified();
    const loc = this.current;
    if (!loc || this.loadingMore || this.listLoading || !this.hasMore || this.displayOnly) return;
    const token = this.listToken;
    const next = this.page + 1;
    this.loadingMore = true;
    try {
      const page = await api.listMessages(loc.accountId, loc.folder, next, PAGE_SIZE);
      if (token !== this.listToken) return;
      // A page of another generation (or one that cannot be tied to the list's) is never appended: reload.
      const pageValidity = page.uidValidity ?? null;
      if ((this.listValidity !== null || pageValidity !== null) && this.listValidity !== pageValidity) {
        this.loadingMore = false;
        await this.loadList();
        return;
      }
      this.rememberRecipients(loc.accountId, page.messages);
      const known = new Set(this.messages.map((m) => m.uid));
      const fresh = page.messages.filter((m) => !known.has(m.uid));
      this.messages = [...this.messages, ...fresh.sort(byNewest)];
      this.total = page.total;
      this.page = next;
      // Guard against an endless loop if the server returns nothing new.
      if (!page.messages.length) this.total = this.messages.length;
    } catch (e) {
      if (token === this.listToken) toasts.error(tr(`Could not load more messages: ${errorMessage(e)}`, `No se pudieron cargar más mensajes: ${errorMessage(e)}`));
    } finally {
      if (token === this.listToken) this.loadingMore = false;
    }
  }

  async refresh() {
    if (this.searchActive && !this.unified) await this.search(this.searchQuery);
    else await this.loadList();
  }

  async search(query: string) {
    const loc = this.current;
    const q = query.trim();
    if (!loc) return;
    if (!q) return this.clearSearch();
    const token = ++this.listToken;
    this.cancelPointerMove();
    this.selectedRows = [];
    this.selectionAnchor = null;
    this.searchQuery = q;
    this.searchActive = true;
    this.listLoading = true;
    this.pendingState = null; // entering folder search: another list
    this.listError = null;
    this.syncError = null;
    try {
      const page = await api.searchMessages(loc.accountId, loc.folder, q);
      if (token !== this.listToken) return;
      // A page without a generation is unbound: it keeps nothing, and moves from it are refused.
      const previousValidity = this.listValidity;
      // A page without a generation must not inherit an older one: its rows stay
      // unbound, so moves and deletes refuse them and ask for a refresh.
      this.listValidity = page.uidValidity ?? null;
      this.rememberRecipients(loc.accountId, page.messages);
      this.cancelPointerMove();
      this.listRevision++;
      this.messages = [...page.messages].sort(byNewest);
      this.folderListReplaced(previousValidity, this.listValidity);
      this.total = page.total;
      this.keepCursorValid();
    } catch (e) {
      if (token !== this.listToken) return;
      this.listError = errorMessage(e);
      this.listRevision++;
      this.messages = [];
      this.folderListReplaced(this.listValidity, null);
    } finally {
      if (token === this.listToken) this.listLoading = false;
    }
  }

  async clearSearch() {
    if (this.unified && this.unifiedView === "search") {
      this.selectedRows = [];
      this.selectionAnchor = null;
      await this.selectUnified("all");
      return;
    }
    if (!this.searchActive) {
      this.searchQuery = "";
      return;
    }
    this.searchActive = false;
    this.pendingState = null; // leaving folder search: another list
    this.searchQuery = "";
    this.selectedRows = [];
    this.selectionAnchor = null;
    await this.loadList();
  }

  /**
   * Call right after a folder list was replaced. Selection, anchor, cursor, reader and drag
   * survive only when the previous and the new UIDVALIDITY are both known and equal; in every
   * other case the same UID may be another message, so nothing carries over.
   */
  private folderListReplaced(previous: number | null, next: number | null) {
    if (previous !== null && next !== null && previous === next) return;
    this.dropStaleSelection("all");
    this.closeReader();
  }

  private keepCursorValid() {
    if (this.cursorUid !== null && !this.messages.some((m) => this.rowId(m) === this.cursorUid)) this.cursorUid = null;
    const visible = new Set(this.messages.map((m) => this.rowId(m)));
    this.selectedRows = this.selectedRows.filter((id) => visible.has(id));
    if (this.selectionAnchor !== null && !visible.has(this.selectionAnchor)) this.selectionAnchor = null;
  }

  selectRow(row: number, toggle: boolean, range: boolean) {
    const next = selectRow(this.visibleMessages.map((m) => this.rowId(m)), this.selectedRows, this.selectionAnchor, row, toggle, range);
    this.selectedRows = next.selected;
    this.selectionAnchor = next.anchor;
  }

  clickRow(row: number, toggle: boolean, range: boolean) {
    if (toggle || range) {
      // Ctrl+click after opening a message selects both, as in desktop mail clients.
      const opened = this.openUid;
      if (toggle && !this.selectedRows.length && opened !== null && opened !== row) this.selectedRows = [opened];
      this.selectRow(row, toggle, range);
      return;
    }
    // A plain click only opens the message; it never starts a multi-selection.
    this.selectedRows = [];
    this.selectionAnchor = row;
    void this.open(row);
  }

  beginPointerMove(row: number, pointerId: number, x: number, y: number) {
    // Cached rows may start a drag too: the drop refreshes the list first (see endPointerMove).
    if (this.batchBusy || !this.find(row)) return;
    this.cancelPointerMove();
    // The identity of what was pressed (or of the whole selection when the pressed row is part of it), taken now.
    const pressed = this.selectedRows.includes(row) ? [...this.selectedRows] : [row];
    const snapshot = pressed.map((r) => this.identityOf(r));
    this.pointerMove = { row, pointerId, x, y, dragging: false, snapshot: snapshot.filter((i): i is DragIdentity => !!i), pressed: snapshot.every((i) => !!i) ? pressed : [] };
  }

  /** Cancels an armed or active gesture when the list no longer holds every snapshotted row (same UID and generation). */
  private checkGesture() {
    const gesture = this.pointerMove;
    if (gesture && (!gesture.pressed.length || !this.resolveSnapshot(gesture.snapshot, true))) this.cancelPointerMove();
  }

  /** What each dragged row was when the drag began; the drop re-checks it against the list on screen. */
  private identityOf(row: number): DragIdentity | null {
    const m = this.find(row);
    const loc = this.locationOf(m);
    if (!m || !loc) return null;
    return { accountId: loc.accountId, folder: loc.folder, uid: m.uid, validity: m.uidValidity ?? (m.accountId ? null : this.listValidity), cached: !!m.cached };
  }

  updatePointerMove(pointerId: number, x: number, y: number): boolean {
    const gesture = this.pointerMove;
    if (!gesture || gesture.pointerId !== pointerId) return false;
    if (!gesture.dragging && Math.hypot(x - gesture.x, y - gesture.y) >= 6) {
      // The rows must still be the messages that were pressed (same UID and generation), else nothing is dragged.
      const live = gesture.pressed.length ? this.resolveSnapshot(gesture.snapshot, true) : null;
      if (!live) {
        this.cancelPointerMove();
        return false;
      }
      if (!this.selectedRows.includes(gesture.row)) this.selectRow(gesture.row, false, false);
      this.dragRows = live;
      gesture.dragging = true;
    }
    return gesture.dragging;
  }

  /** A pointer is down on a row (armed or already dragging). */
  get pointerArmed() {
    return this.pointerMove !== null;
  }

  cancelPointerMove(pointerId?: number) {
    if (pointerId !== undefined && this.pointerMove?.pointerId !== pointerId) return;
    this.pointerMove = null;
    this.dragRows = [];
    this.dragHover = null;
  }

  /** Highlights the folder under the cursor when it can accept the drag. */
  updateDragHover(target: { accountId: string; folder: string } | null) {
    const valid = !!target && this.dragRows.length > 0 && !!this.folders[target.accountId]?.some((f) => f.selectable && f.path === target.folder) &&
      !this.dragSourceIs(target);
    const next = valid ? target : null;
    if (next?.accountId !== this.dragHover?.accountId || next?.folder !== this.dragHover?.folder) this.dragHover = next;
  }

  /** Every dragged row comes from this folder: dropping there would move nothing. */
  private dragSourceIs(target: { accountId: string; folder: string }) {
    const snapshot = this.pointerMove?.snapshot ?? [];
    return snapshot.length > 0 && snapshot.every((i) => i.accountId === target.accountId && i.folder === target.folder);
  }

  /** The live row each snapshot identity still is (same account, folder, UID and generation), or null when anything differs. */
  private resolveSnapshot(snapshot: DragIdentity[], allowCached = false): number[] | null {
    const rows: number[] = [];
    for (const w of snapshot) {
      const m = this.messages.find((x) => {
        const loc = this.locationOf(x);
        const validity = x.uidValidity ?? (x.accountId ? null : this.listValidity);
        return (allowCached || !x.cached) && x.uid === w.uid && loc?.accountId === w.accountId && loc.folder === w.folder && w.validity !== null && validity === w.validity;
      });
      if (!m) return null;
      rows.push(this.rowId(m));
    }
    return rows;
  }

  async endPointerMove(pointerId: number, target: { accountId: string; folder: string } | null) {
    const gesture = this.pointerMove;
    if (!gesture || gesture.pointerId !== pointerId) return;
    const snapshot = gesture.snapshot;
    this.cancelPointerMove(pointerId);
    if (!gesture.dragging || !target || this.batchBusy || !snapshot.length) return;
    if (!this.folders[target.accountId]?.some((folder) => folder.selectable && folder.path === target.folder)) return;
    if (snapshot.every((i) => i.accountId === target.accountId && i.folder === target.folder)) return;
    const changed = () => toasts.error(tr("The list changed before the messages were dropped, so nothing was moved.", "La lista cambió antes de soltar los mensajes, así que no se movió nada."));
    if (snapshot.some((i) => i.cached)) {
      // Header-index rows: their UIDs are only trusted once the server list confirms the same generation.
      await this.loadList();
      if (this.displayOnly) {
        toasts.error(tr("The folder could not be synced, so the messages were not moved. Try again when you are online.", "No se pudo sincronizar la carpeta, así que no se movieron los mensajes. Inténtalo de nuevo con conexión."));
        return;
      }
    }
    // Compare what is on screen now with what the drag began with, never with the row's current flags.
    const rows = this.resolveSnapshot(snapshot);
    if (!rows) return changed();
    const groups = this.selectedGroups(rows);
    if (!groups.length || groups.reduce((n, group) => n + group.rows.length, 0) !== rows.length) return;
    await this.moveSelected(target.accountId, target.folder, rows);
  }

  private selectedGroups(rows = this.selectedRows) {
    const groups: DeleteGroup[] = [];
    for (const row of rows) {
      const message = this.find(row);
      const loc = this.locationOf(message);
      if (!message || message.cached || !loc) continue;
      // The generation of the list the row came from (unified rows carry their own).
      // Rows read under different generations never share a group: each UID is only
      // ever sent with the generation it was listed under.
      const validity = message.uidValidity ?? (message.accountId ? null : this.listValidity);
      let group = groups.find((g) => g.accountId === loc.accountId && g.folder === loc.folder && g.validity === validity);
      if (!group) groups.push((group = { ...loc, uids: [], rows: [], validity }));
      group.uids.push(message.uid);
      group.rows.push(row);
    }
    return groups;
  }

  get selectionAccount(): string | null {
    return this.rowsAccount(this.selectedRows);
  }

  /** The single account all given rows belong to, or null. */
  rowsAccount(rows: number[]): string | null {
    const groups = this.selectedGroups(rows);
    return groups.length && groups.every((g) => g.accountId === groups[0].accountId) ? groups[0].accountId : null;
  }

  async setSelectedSeen(seen: boolean, rows = this.selectedRows) {
    if (this.batchBusy) return;
    const groups = this.selectedGroups(rows);
    const view = this.viewKey();
    this.batchBusy = true;
    try {
      for (const g of groups) {
        try {
          await api.setFlag(g.accountId, g.folder, g.uids, "seen", seen);
          if (this.viewKey() === view) for (const row of g.rows) {
            const m = this.find(row);
            if (m && this.locationOf(m)?.accountId === g.accountId && this.locationOf(m)?.folder === g.folder && g.uids.includes(m.uid)) m.seen = seen;
          }
          if (!seen && this.viewKey() === view && this.openUid !== null && g.rows.includes(this.openUid)) this.closeReader();
          void this.refreshStatus(g.accountId, [g.folder]);
        } catch (e) {
          toasts.error(tr(`Could not mark messages in ${g.folder} (${g.accountId}): ${errorMessage(e)}`, `No se pudieron marcar los mensajes en ${g.folder} (${g.accountId}): ${errorMessage(e)}`));
        }
      }
    } finally { this.batchBusy = false; }
  }

  /** Stars or unstars the given rows (context menu on one row or the selection). */
  async setRowsFlagged(rows: number[], flagged: boolean) {
    const view = this.viewKey();
    for (const g of this.selectedGroups(rows)) {
      const before = g.rows.map((row) => this.find(row)?.flagged ?? false);
      for (const row of g.rows) {
        const m = this.find(row);
        if (m) m.flagged = flagged;
      }
      try {
        await api.setFlag(g.accountId, g.folder, g.uids, "flagged", flagged);
      } catch (e) {
        if (this.viewKey() === view) g.rows.forEach((row, i) => { const again = this.find(row); if (again) again.flagged = before[i]; });
        toasts.error(tr(`Could not ${flagged ? "flag" : "unflag"} messages: ${errorMessage(e)}`, `No se pudo ${flagged ? "destacar" : "quitar el destacado de los"} mensajes: ${errorMessage(e)}`));
      }
    }
  }

  /**
   * The "delete permanently" confirmation: the rows shown, the view they came from and the exact
   * targets (account, folder, UIDs). Confirming deletes those targets and nothing else.
   */
  private pendingState = $state<{ rows: number[]; view: string; groups: DeleteGroup[] } | null>(null);

  /** Rows waiting for confirmation; null (and discarded) once the list moved away from where they came from. */
  get pendingDelete(): number[] | null {
    const pending = this.pendingState;
    return pending && pending.view === this.viewKey() ? pending.rows : null;
  }

  set pendingDelete(value: null) {
    this.pendingState = value;
  }

  private askPermanent(view: string, groups: DeleteGroup[]) {
    this.pendingState = { rows: groups.flatMap((g) => g.rows), view, groups };
  }

  /**
   * Delete key / context menu / toolbar: acts on the whole selection when `row` is part of it
   * (or there is no row), else on that row. Permanent deletes (inside Trash) ask first.
   */
  requestDelete(row: number | null = null, only = false) {
    const rows = row === null ? [...this.selectedRows] : only ? [row] : actionRows(row, this.selectedRows);
    const groups = this.selectedGroups(rows);
    if (!groups.length) return;
    // Inside the resolved Trash a delete is permanent: always ask first, even for one message.
    if (needsPermanentConfirm(groups.map((g) => this.folderRole(g.accountId, g.folder)))) {
      this.askPermanent(this.viewKey(), groups);
      return;
    }
    if (rows.length === 1) void this.deleteMessage(rows[0]);
    else void this.deleteRows(rows);
  }

  /** The resolved role of a loaded folder (null when it has none or is not loaded). */
  folderRole(accountId: string, folder: string): string | null {
    return this.folders[accountId]?.find((f) => f.path === folder)?.role ?? null;
  }

  /** The folder role of a list row (the open message's folder for the reader). */
  roleOfRow(row: number | null): string | null {
    const loc = this.locationOf(this.find(row));
    return loc ? this.folderRole(loc.accountId, loc.folder) : null;
  }

  async confirmDelete() {
    const pending = this.pendingState;
    this.pendingState = null;
    // A prompt whose list is gone is dropped; the targets are never re-resolved against another view.
    if (!pending?.rows.length || pending.view !== this.viewKey()) return;
    await this.deleteRows(pending.rows, true, pending.groups, pending.view);
  }

  /** True while this row still is the very message of the target (same account, folder and UID). */
  private rowIsTarget(row: number, g: DeleteGroup): boolean {
    const m = this.find(row);
    const loc = this.locationOf(m);
    return !!m && !!loc && loc.accountId === g.accountId && loc.folder === g.folder && m.uid === g.uids[g.rows.indexOf(row)];
  }

  /** Deletes the given rows (moves to Trash, or deletes for good inside Trash). */
  async deleteRows(rows: number[], allowPermanent = false, targets?: DeleteGroup[], originView?: string) {
    const view = originView ?? this.viewKey();
    if (this.viewKey() !== view) return;
    // The generation and revision of the list the UIDs come from, captured before any await.
    const listGen = this.listValidity;
    const revision = this.listRevision;
    const needConfirm: DeleteGroup[] = [];
    const wasOpen = this.openUid;
    const openIndex = wasOpen === null ? -1 : this.messages.findIndex((m) => this.rowId(m) === wasOpen);
    let deleted = 0;
    let failed = 0;
    let permanentCount = 0;
    let cancelled = false;
    for (const g of targets ?? this.selectedGroups(rows)) {
      // Deleting needs a Trash: ask before anything leaves the list. Inside Trash it deletes for good.
      const inTrash = this.folders[g.accountId]?.find((f) => f.path === g.folder)?.role === "trash";
      if (!inTrash && !(await this.ensureRole(g.accountId, "trash", false))) {
        cancelled = true;
        continue;
      }
      if (this.viewKey() !== view) return;
      // Every delete (to Trash or for good) is bound to the folder generation the UIDs were listed under.
      if (g.validity === null) {
        failed += g.uids.length;
        toasts.error(tr("Could not confirm that the messages are still the same ones; refresh the list and try again. Nothing was deleted.", "No se pudo confirmar que sean los mismos mensajes; actualiza la lista e inténtalo de nuevo. No se eliminó nada."));
        if (this.viewKey() === view) void this.loadList();
        continue;
      }
      const removed = g.rows.filter((row) => this.rowIsTarget(row, g)).map((row) => this.removeLocal(row)).filter((r): r is NonNullable<typeof r> => !!r);
      this.selectedRows = this.selectedRows.filter((row) => !g.rows.includes(row));
      try {
        const result = await this.withRole(g.accountId, () => api.deleteMessages(g.accountId, g.folder, g.uids, allowPermanent, g.validity));
        g.uids.forEach((uid) => this.dropDetail(g.accountId, g.folder, uid));
        void this.refreshStatus(g.accountId, [g.folder]);
        deleted += g.uids.length;
        // What the server really did decides the message, not where we thought the folder was.
        if (resolveOutcome(result, inTrash) === "deleted") permanentCount += g.uids.length;
      } catch (e) {
        for (const r of [...removed].reverse()) this.restoreLocal(view, r, revision, listGen);
        if (e instanceof RolePromptCancelled) {
          cancelled = true;
          continue;
        }
        // The server decided this would delete for good: nothing changed, ask the user.
        if (isConfirmPermanent(e)) {
          // Only if the list was not refreshed into another generation meanwhile (its UIDs would mean other messages).
          if (this.unified || this.listValidity === listGen) needConfirm.push(g);
          continue;
        }
        failed += g.uids.length;
        // The folder was recreated since the list was read: nothing was deleted; show the real list.
        if (isStaleFolder(e) && this.viewKey() === view) void this.loadList();
        toasts.error(tr(`Could not delete messages in ${g.folder} (${g.accountId}): ${errorMessage(e)}`, `No se pudieron eliminar los mensajes en ${g.folder} (${g.accountId}): ${errorMessage(e)}`));
      }
    }
    if (this.viewKey() === view && wasOpen !== null && this.openUid === null && !this.find(wasOpen)) this.openNeighbour(openIndex);
    if (needConfirm.length && this.viewKey() === view) this.askPermanent(view, needConfirm);
    if (cancelled) toasts.info(tr("Nothing was deleted: no Trash folder was chosen.", "No se eliminó nada: no se eligió la Papelera."));
    if (deleted) {
      const trashedCount = deleted - permanentCount;
      const text = permanentCount && trashedCount
        ? { en: `${trashedCount} messages moved to Trash; ${permanentCount} deleted permanently`, es: `${trashedCount} mensajes movidos a la papelera; ${permanentCount} eliminados permanentemente` }
        : deleted === 1 && !failed
          ? deleteToastText(permanentCount ? "deleted" : "trashed", 1)
          : deleteSummary(deleted, failed, permanentCount > 0);
      if (failed) toasts.info(tr(text.en, text.es));
      else toasts.success(tr(text.en, text.es));
    }
  }

  /** Opens a row if needed, then starts a reply/forward on it (context menu on a row that is not open). */
  async composeFor(row: number, mode: "reply" | "replyAll" | "forward") {
    if (this.openUid !== row || !this.detail) await this.open(row);
    if (this.openUid === row && this.detail) this.startCompose(mode);
  }

  /**
   * Es spam / No es spam on rows: Es spam acts on rows outside Junk (moves to the resolved
   * Junk, asking for it when unknown), No es spam on rows in Junk (back to INBOX). The
   * backend marks read / sets the keywords only when the server allows it.
   */
  async reportSpam(spam: boolean, rows = this.selectedRows) {
    if (this.batchBusy || this.specialBusy) return;
    const view = this.viewKey();
    const wasOpen = this.openUid;
    const openIndex = wasOpen === null ? -1 : this.messages.findIndex((m) => this.rowId(m) === wasOpen);
    const groups = this.selectedGroups([...rows]).filter((g) => (this.folderRole(g.accountId, g.folder) === "junk") !== spam);
    if (!groups.length) return;
    const listGen = this.listValidity;
    const revision = this.listRevision;
    this.specialBusy = true;
    let done = 0;
    try {
      for (const g of groups) {
        if (spam && !(await this.ensureRole(g.accountId, "junk", false))) {
          toasts.info(tr("Nothing was moved: no Junk folder was chosen.", "No se movió nada: no se eligió la carpeta de correo no deseado."));
          continue;
        }
        if (this.viewKey() !== view) return;
        if (g.validity === null) {
          toasts.error(tr("The folder list is out of date. Refresh it and try again.", "La lista de la carpeta está desactualizada. Actualízala e inténtalo de nuevo."));
          continue;
        }
        const validity = g.validity;
        const removed = g.rows.map((row) => this.removeLocal(row)).filter((r): r is NonNullable<typeof r> => !!r);
        this.selectedRows = this.selectedRows.filter((row) => !g.rows.includes(row));
        try {
          await this.withRole(g.accountId, () => api.reportSpam(g.accountId, g.folder, g.uids, validity, spam));
          g.uids.forEach((uid) => this.dropDetail(g.accountId, g.folder, uid));
          void this.refreshStatus(g.accountId, [g.folder, ...(spam ? [] : ["INBOX"])]);
          done += g.uids.length;
        } catch (e) {
          for (const r of [...removed].reverse()) this.restoreLocal(view, r, revision, listGen);
          if (e instanceof RolePromptCancelled) continue;
          toasts.error(tr(`Could not update messages in ${g.folder} (${g.accountId}): ${errorMessage(e)}`, `No se pudieron actualizar los mensajes en ${g.folder} (${g.accountId}): ${errorMessage(e)}`));
        }
      }
      if (this.viewKey() === view && wasOpen !== null && this.openUid === null && !this.find(wasOpen)) this.openNeighbour(openIndex);
    } finally {
      this.specialBusy = false;
    }
    if (done) {
      const text = spamToastText(spam, done);
      toasts.success(tr(text.en, text.es));
    }
  }

  async moveToSpecial(role: "archive" | "junk", rows = this.selectedRows) {
    if (this.batchBusy || this.specialBusy) return;
    const view = this.viewKey();
    const listToken = this.listToken;
    const groups = this.selectedGroups([...rows]);
    const accounts = [...new Set(groups.map((group) => group.accountId))];
    this.specialBusy = true;
    try {
      for (const accountId of accounts) {
        if (!this.folders[accountId]) await this.loadFolders(accountId);
        if (this.viewKey() !== view || this.listToken !== listToken || this.batchBusy) return;
        if (!this.folders[accountId] && this.foldersError[accountId]) {
          toasts.error(tr(`Could not load folders for account ${accountId}: ${this.foldersError[accountId]}. Retry loading folders.`, `No se pudieron cargar las carpetas de la cuenta ${accountId}: ${this.foldersError[accountId]}. Intenta cargar las carpetas nuevamente.`));
          continue;
        }
        let target = this.folders[accountId]?.find((folder) => folder.role === role && folder.selectable);
        if (!target) {
          // Not detected and not mapped: ask which folder it is, then use it.
          if (!(await this.askForRole(accountId, role))) continue;
          if (this.viewKey() !== view || this.listToken !== listToken || this.batchBusy) return;
          target = this.folders[accountId]?.find((folder) => folder.role === role && folder.selectable);
        }
        if (!target) {
          toasts.error(tr(`No ${role} folder advertised for account ${accountId}. Configure a ${role} folder on the server and refresh folders.`, `La cuenta ${accountId} no tiene una carpeta de ${role === "archive" ? "archivo" : "correo no deseado"} anunciada. Configúrala en el servidor y actualiza las carpetas.`));
          continue;
        }
        const accountRows = groups.filter((group) => group.accountId === accountId).flatMap((group) => group.rows);
        await this.moveSelected(accountId, target.path, accountRows);
      }
    } finally {
      this.specialBusy = false;
    }
  }

  /** Every move carries the UIDVALIDITY the UIDs were listed under; the server refuses a changed one. */
  async moveSelected(accountId: string, target: string, rows = this.selectedRows) {
    if (this.batchBusy) return;
    const groups = this.selectedGroups(rows);
    const targetFolder = this.folders[accountId]?.find((f) => f.path === target && f.selectable);
    if (!groups.length || !targetFolder) {
      toasts.error(tr("Select messages and a valid destination folder.", "Selecciona mensajes y una carpeta de destino válida."));
      return;
    }
    // One source folder listed under two generations: its UIDs cannot all be trusted. Refresh instead of moving.
    if (groups.some((g, i) => groups.findIndex((o) => o.accountId === g.accountId && o.folder === g.folder) !== i)) {
      toasts.error(tr("The list changed; refresh and try again.", "La lista cambió; actualizá e intentá de nuevo."));
      void this.loadList();
      return;
    }
    const view = this.viewKey();
    const wasOpen = this.openUid;
    const openIndex = wasOpen === null ? -1 : this.messages.findIndex((m) => this.rowId(m) === wasOpen);
    const tally = emptyTally();
    const crossTotal = groups.filter((g) => g.accountId !== accountId).reduce((n, g) => n + g.uids.length, 0);
    let crossDone = 0;
    let stale = false;
    let progress: number | null = null;
    this.batchBusy = true;
    try {
      for (const g of groups) {
        if (movePath(g.accountId, accountId) === "cross-account") {
          // Another account's folder: copy then remove, one message at a time.
          for (let i = 0; i < g.uids.length; i++) {
            if (crossTotal > 1) {
              const text = crossMoveProgress(++crossDone, crossTotal);
              if (progress === null) progress = toasts.show("info", tr(text.en, text.es), 120_000);
              else toasts.update(progress, tr(text.en, text.es));
            }
            let results: MoveResult[];
            try {
              // Without the listed generation the UIDs cannot be trusted: refresh instead of guessing.
              if (g.validity === null) throw new Error(tr("The folder list is out of date. Refresh it and try again.", "La lista de la carpeta está desactualizada. Actualízala e inténtalo de nuevo."));
              results = await api.moveAcrossAccounts(g.accountId, g.folder, [g.uids[i]], g.validity, accountId, target);
            } catch (e) {
              results = [{ uid: g.uids[i], status: "failed", reason: errorMessage(e) }];
            }
            tallyResults(results, tally);
            if (results[0]?.status !== "moved") continue;
            this.dropDetail(g.accountId, g.folder, g.uids[i]);
            if (this.viewKey() !== view) continue;
            const m = this.find(g.rows[i]);
            const loc = this.locationOf(m);
            if (m && loc?.accountId === g.accountId && loc.folder === g.folder && m.uid === g.uids[i]) this.removeLocal(g.rows[i]);
            this.selectedRows = this.selectedRows.filter((row) => row !== g.rows[i]);
          }
          void this.refreshStatus(g.accountId, [g.folder]);
          void this.refreshStatus(accountId, [target]);
          continue;
        }
        if (g.folder === target) continue;
        try {
          // The generation the UIDs were listed under: the server refuses the move if it changed.
          // Without the listed generation the UIDs cannot be trusted: refresh instead of guessing.
          if (g.validity === null) {
            stale = true;
            throw new Error(tr("The folder list is out of date. Refresh it and try again.", "La lista de la carpeta está desactualizada. Actualízala e inténtalo de nuevo."));
          }
          await api.moveMessages(g.accountId, g.folder, g.uids, target, g.validity);
          for (let i = 0; i < g.rows.length; i++) {
            this.dropDetail(g.accountId, g.folder, g.uids[i]);
            if (this.viewKey() !== view) continue;
            const m = this.find(g.rows[i]);
            const loc = this.locationOf(m);
            if (m && loc?.accountId === g.accountId && loc.folder === g.folder && m.uid === g.uids[i]) this.removeLocal(g.rows[i]);
          }
          if (this.viewKey() === view) this.selectedRows = this.selectedRows.filter((row) => !g.rows.includes(row));
          void this.refreshStatus(g.accountId, [g.folder, target]);
        } catch (e) {
          toasts.error(tr(`Could not move messages in ${g.folder} (${g.accountId}): ${errorMessage(e)}`, `No se pudieron mover los mensajes en ${g.folder} (${g.accountId}): ${errorMessage(e)}`));
        }
      }
      // The open message was moved away: show the one that took its place, like after a delete.
      if (this.viewKey() === view && wasOpen !== null && this.openUid === null && !this.find(wasOpen)) this.openNeighbour(openIndex);
    } finally {
      this.batchBusy = false;
      if (progress !== null) toasts.dismiss(progress);
    }
    if (stale && this.viewKey() === view) void this.loadList();
    if (tally.moved + tally.copiedOnly + tally.markedDeleted + tally.removalUnconfirmed + tally.failed) {
      const email = this.accounts.find((a) => a.id === accountId)?.email ?? accountId;
      const summary = crossMoveSummary(tally, `${targetLabel(targetFolder)} (${email})`);
      toasts[summary.kind](tr(summary.en, summary.es));
    }
  }

  /** Loads the folders of every account that has none yet (the Move menus list all accounts). */
  loadMissingFolders() {
    for (const account of this.accounts) {
      if (!this.folders[account.id] && !this.foldersLoading[account.id]) void this.loadFolders(account.id);
    }
  }

  /** Finds a list item by row id (its UID outside the unified list). */
  find(row: number | null) {
    return row === null ? undefined : this.messages.find((m) => this.rowId(m) === row);
  }

  moveCursor(delta: number) {
    const visible = this.visibleMessages;
    if (!visible.length) return;
    const i = visible.findIndex((m) => this.rowId(m) === this.cursorUid);
    const next = i < 0 ? (delta > 0 ? 0 : visible.length - 1) : Math.min(visible.length - 1, Math.max(0, i + delta));
    this.cursorUid = this.rowId(visible[next]);
    if (next >= visible.length - 5) void this.loadMore();
  }

  // ---------- Reader ----------

  closeReader() {
    clearTimeout(this.readTimer);
    this.detailToken++;
    this.openUid = null;
    this.openLoc = null;
    this.detail = null;
    this.detailError = null;
    this.detailLoading = false;
  }

  /** Opens a message; `row` is its row id (its UID outside the unified list). */
  async open(row: number) {
    if (this.compose && this.composeInline) {
      // An inline reply belongs to the open message: keep it, or save it before moving on.
      if (row === this.openUid) return;
      if (this.inlineCloser && !(await this.inlineCloser())) return;
    }
    const summary = this.find(row);
    if (summary?.cached) return; // display-only until the server list replaces it
    const loc = this.locationOf(summary);
    if (!loc) return;
    const uid = summary?.uid ?? row;
    if (this.folders[loc.accountId]?.find((f) => f.path === loc.folder)?.role === "drafts") {
      this.cursorUid = row;
      await this.resumeDraft(loc.accountId, uid);
      return;
    }
    const view = this.viewKey();
    this.cursorUid = row;
    this.openUid = row;
    this.openLoc = loc;
    if (!this.folders[loc.accountId] && !this.foldersLoading[loc.accountId]) void this.loadFolders(loc.accountId);
    this.detailError = null;
    const token = ++this.detailToken;
    clearTimeout(this.readTimer); // another message opened: its pending "mark as read" is cancelled
    const wasUnread = summary ? !summary.seen : false;
    // With "after N seconds" or "manually" the message stays unread for now.
    const defer = wasUnread && this.reading.mode !== "open";
    if (summary && !defer) summary.seen = true; // optimistic: get_message marks read

    // Captured before anything is fetched: a late response for another generation is never cached or shown.
    const generation = this.rowGeneration(summary);
    const key = generation === null ? null : this.cacheKey(loc.accountId, loc.folder, uid, generation);
    let cached = key === null ? undefined : this.detailCache.get(key);
    // Never serve a body fetched with images allowed for a folder that is Junk now.
    if (cached && cached.remoteImages === "shown" && this.folderRole(loc.accountId, loc.folder) === "junk") {
      if (key !== null) this.detailCache.delete(key);
      cached = undefined;
    }
    if (cached) {
      this.detail = cached;
      this.detailLoading = false;
      // Opening again must still mark it read on the server if it was marked unread meanwhile.
      if (defer) this.scheduleRead(row);
      else if (wasUnread) {
        api.setFlag(loc.accountId, loc.folder, [uid], "seen", true).then(
          () => void this.refreshStatus(loc.accountId, [loc.folder]),
          (e) => {
            const m = this.viewKey() === view ? this.find(row) : undefined;
            if (m) m.seen = false;
            toasts.error(tr(`Could not mark as read: ${errorMessage(e)}`, `No se pudo marcar como leído: ${errorMessage(e)}`));
          },
        );
      }
      return;
    }

    this.detail = null;
    this.detailLoading = true;
    try {
      // Every row type sends the generation it was listed under: the server refuses a changed one.
      const detail = await api.getMessage(loc.accountId, loc.folder, uid, false, generation);
      this.rememberRecipients(loc.accountId, [detail]);
      const listed = this.viewKey() === view ? this.find(row) : undefined;
      // Only a row that still has the generation the fetch started under may fill the cache or be shown.
      const sameGeneration = generation !== null && !!listed && this.rowGeneration(listed) === generation;
      if (key !== null && sameGeneration) this.detailCache.set(key, detail);
      if (!sameGeneration && generation !== null) return;
      if (listed) (listed as FilterableMessage).hasAttachments = detail.attachments.length > 0;
      // get_message reads with BODY[] and so marks the message seen on the server: undo that when deferring.
      const reverted = defer ? this.keepUnread(loc, uid, row, view) : null;
      if (token !== this.detailToken) return;
      this.detail = detail;
      if (reverted) void reverted.then((ok) => { if (ok && this.openUid === row && token === this.detailToken) this.scheduleRead(row); });
      else if (wasUnread) void this.refreshStatus(loc.accountId, [loc.folder]);
    } catch (e) {
      const m = this.viewKey() === view ? this.find(row) : undefined;
      if (m && wasUnread) m.seen = false;
      if (token !== this.detailToken) return;
      if (isStaleFolder(e) && this.viewKey() === view) {
        this.staleDetail();
        return;
      }
      this.detailError = errorMessage(e);
    } finally {
      if (token === this.detailToken) this.detailLoading = false;
    }
  }

  /** The server says the open message's folder changed generation: show nothing of it and refresh the list. */
  private staleDetail() {
    this.closeReader();
    toasts.error(tr("The message changed on the server; the list was refreshed.", "El mensaje cambió en el servidor; la lista se actualizó."));
    void this.refresh();
  }

  /** Puts the unread flag back after get_message read the message; false when the server refused. */
  private async keepUnread(loc: Location, uid: number, row: number, view: string): Promise<boolean> {
    try {
      await api.setFlag(loc.accountId, loc.folder, [uid], "seen", false);
      void this.refreshStatus(loc.accountId, [loc.folder]);
      return true;
    } catch (e) {
      const m = this.viewKey() === view ? this.find(row) : undefined;
      if (m) m.seen = true; // the server did mark it read
      toasts.error(tr(`Could not keep the message unread: ${errorMessage(e)}`, `No se pudo mantener el mensaje como no leído: ${errorMessage(e)}`));
      return false;
    }
  }

  /** In "after N seconds" mode, marks the open message read once it has stayed open. */
  private scheduleRead(row: number) {
    clearTimeout(this.readTimer);
    if (this.reading.mode !== "delay") return;
    this.readTimer = setTimeout(() => {
      const m = this.find(row);
      if (this.openUid === row && m && !m.seen) void this.setSeen(row, true);
    }, this.reading.seconds * 1000);
  }

  /** Re-fetches the open message with remote images shown (this message only). */
  async showRemoteImages() {
    if (this.openIsCached) return;
    const loc = this.activeLocation;
    const openRow = this.find(this.openUid);
    const uid = openRow?.uid ?? this.detail?.uid ?? null;
    if (!loc || uid === null) return;
    const generation = this.rowGeneration(openRow);
    const token = ++this.detailToken;
    try {
      const openUid = this.openUid;
      const detail = await api.getMessage(loc.accountId, loc.folder, uid, true, generation);
      // Only the same open row, still of the same generation, may be cached or shown.
      const same = generation !== null && this.openUid === openUid && this.rowGeneration(this.find(openUid)) === generation;
      if (same) this.detailCache.set(this.cacheKey(loc.accountId, loc.folder, uid, generation), detail);
      if (same && token === this.detailToken) this.detail = detail;
    } catch (e) {
      if (isStaleFolder(e) && token === this.detailToken) {
        this.staleDetail();
        return;
      }
      toasts.error(tr(`Could not load images: ${errorMessage(e)}`, `No se pudieron cargar las imágenes: ${errorMessage(e)}`));
    }
  }

  async loadTrustedSenders() {
    try {
      this.trustedSenders = await api.listTrustedSenders();
    } catch (e) {
      toasts.error(tr(`Could not load trusted senders: ${errorMessage(e)}`, `No se pudieron cargar los remitentes de confianza: ${errorMessage(e)}`));
    }
  }

  /** Always show images from this sender, then reload the open message. */
  async trustSender(email: string) {
    if (this.openIsCached) return;
    try {
      await api.trustSender(email);
    } catch (e) {
      toasts.error(tr(`Could not trust sender: ${errorMessage(e)}`, `No se pudo agregar el remitente de confianza: ${errorMessage(e)}`));
      return;
    }
    this.detailCache.clear(); // cached messages from this sender were fetched with images blocked
    await this.loadTrustedSenders();
    await this.showRemoteImages();
    toasts.success(tr(`Images from ${email} will be shown`, `Se mostrarán las imágenes de ${email}`));
  }

  async untrustSender(email: string) {
    try {
      await api.untrustSender(email);
    } catch (e) {
      toasts.error(tr(`Could not remove sender: ${errorMessage(e)}`, `No se pudo eliminar el remitente: ${errorMessage(e)}`));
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
    if (!loc || !m || m.cached) return;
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
      toasts.error(tr(`Could not mark as ${seen ? "read" : "unread"}: ${errorMessage(e)}`, `No se pudo marcar como ${seen ? "leído" : "no leído"}: ${errorMessage(e)}`));
    }
  }

  async toggleFlag(row: number) {
    const m = this.find(row);
    const loc = this.locationOf(m);
    if (!loc || !m || m.cached) return;
    const view = this.viewKey();
    const next = !m.flagged;
    m.flagged = next;
    try {
      await api.setFlag(loc.accountId, loc.folder, [m.uid], "flagged", next);
    } catch (e) {
      const again = this.viewKey() === view ? this.find(row) : undefined;
      if (again) again.flagged = !next;
      toasts.error(tr(`Could not ${next ? "flag" : "unflag"} message: ${errorMessage(e)}`, `No se pudo ${next ? "destacar" : "quitar el destacado del"} mensaje: ${errorMessage(e)}`));
    }
  }

  private removeLocal(row: number, openNext = false) {
    const i = this.messages.findIndex((m) => this.rowId(m) === row);
    if (i < 0) return null;
    const message = this.messages[i];
    this.messages.splice(i, 1);
    this.total = Math.max(0, this.total - 1);
    if (this.openUid === row) {
      this.closeReader();
      if (openNext) this.openNeighbour(i);
    }
    if (this.cursorUid === row) {
      const next = this.messages[Math.min(i, this.messages.length - 1)];
      this.cursorUid = next ? this.rowId(next) : null;
    }
    return { message: $state.snapshot(message) as MessageSummary, index: i };
  }

  /** After the open message leaves the list, open the one that took its place (or the previous one). */
  private openNeighbour(index: number) {
    const next = this.messages[Math.min(index, this.messages.length - 1)];
    if (!next) return;
    const row = this.rowId(next);
    this.cursorUid = row;
    void this.open(row);
  }

  /**
   * Puts a removed row back after a failed action. With `listGen` (the list generation the row
   * was read under) a folder list that moved to another generation is left as the server shows it:
   * the old row's UID would mean another message there.
   */
  private restoreLocal(view: string, removed: { message: MessageSummary; index: number }, revision: number, listGen?: number | null) {
    // The list was replaced meanwhile (refresh, search, folder change): it already shows what the
    // server has. Putting a row from the old list back could pair its UID with another message.
    if (revision !== this.listRevision) return;
    if (listGen !== undefined && !this.unified && this.listValidity !== listGen) return;
    // Unified rows carry their own generation: when the list now shows that folder under another
    // one, the old row's UID would mean another message there.
    if (this.unified && removed.message.accountId) {
      const old = this.locationOf(removed.message);
      const moved = this.messages.some((m) => {
        const loc = this.locationOf(m);
        return !!old && !!loc && loc.accountId === old.accountId && loc.folder === old.folder && (m.uidValidity ?? null) !== (removed.message.uidValidity ?? null);
      });
      if (moved) return;
    }
    if (this.viewKey() !== view || this.messages.some((m) => this.rowId(m) === this.rowId(removed.message))) return;
    this.messages.splice(Math.min(removed.index, this.messages.length), 0, removed.message);
    this.total += 1;
  }

  async deleteMessage(row: number, allowPermanent = false) {
    const m = this.find(row);
    const loc = this.locationOf(m);
    if (!loc || !m || m.cached) return;
    // The target pair (uid, generation) is fixed now, before the first await: a refresh must not re-pair them.
    const view = this.viewKey();
    const uid = m.uid;
    const listGen = this.listValidity;
    const revision = this.listRevision;
    const uidValidity = m.uidValidity ?? (m.accountId ? null : listGen);
    const target: DeleteGroup = { accountId: loc.accountId, folder: loc.folder, uids: [uid], rows: [row], validity: uidValidity };
    const inTrashNow = this.folders[loc.accountId]?.find((f) => f.path === loc.folder)?.role === "trash";
    if (!inTrashNow && !(await this.ensureRole(loc.accountId, "trash", false))) {
      toasts.info(tr("Nothing was deleted: no Trash folder was chosen.", "No se eliminó nada: no se eligió la Papelera."));
      return;
    }
    // The row must still be that very message after the wait.
    if (this.viewKey() !== view || !this.rowIsTarget(row, target)) return;
    if (uidValidity === null) {
      toasts.error(tr("Could not confirm that the message is still the same one; refresh the list and try again. Nothing was deleted.", "No se pudo confirmar que sea el mismo mensaje; actualiza la lista e inténtalo de nuevo. No se eliminó nada."));
      void this.loadList();
      return;
    }
    const removed = this.removeLocal(row, true);
    if (!removed) return;
    try {
      const result = await this.withRole(loc.accountId, () => api.deleteMessages(loc.accountId, loc.folder, [uid], allowPermanent, uidValidity));
      this.dropDetail(loc.accountId, loc.folder, uid);
      void this.refreshStatus(loc.accountId, [loc.folder]);
      const text = deleteToastText(resolveOutcome(result, inTrashNow), 1);
      toasts.success(tr(text.en, text.es));
    } catch (e) {
      this.restoreLocal(view, removed, revision, listGen);
      if (isConfirmPermanent(e)) {
        // Only while the list still is the one the message came from; the target is this exact message.
        if (this.viewKey() === view && (this.unified || this.listValidity === listGen)) this.askPermanent(view, [target]);
        return;
      }
      if (e instanceof RolePromptCancelled) {
        toasts.info(tr("Nothing was deleted: no Trash folder was chosen.", "No se eliminó nada: no se eligió la Papelera."));
        return;
      }
      if (isStaleFolder(e) && this.viewKey() === view) void this.loadList();
      toasts.error(tr(`Could not delete message: ${errorMessage(e)}`, `No se pudo eliminar el mensaje: ${errorMessage(e)}`));
    }
  }

  /** Moves one message to `target`, a folder of `accountId` (its own account by default). */
  async moveMessage(row: number, target: string, accountId?: string) {
    const m = this.find(row);
    const loc = this.locationOf(m);
    if (!loc || !m || m.cached) return;
    if (accountId !== undefined && accountId !== loc.accountId) return this.moveSelected(accountId, target, [row]);
    if (target === loc.folder) return;
    const view = this.viewKey();
    const uid = m.uid;
    const validity = m.uidValidity ?? (m.accountId ? null : this.listValidity);
    if (validity === null) {
      toasts.error(tr("The folder list is out of date. Refresh it and try again.", "La lista de la carpeta está desactualizada. Actualízala e inténtalo de nuevo."));
      void this.loadList();
      return;
    }
    // Captured before awaiting: a refreshed list of another generation must not get this row back.
    const listGen = this.listValidity;
    const revision = this.listRevision;
    const removed = this.removeLocal(row);
    if (!removed) return;
    try {
      await api.moveMessages(loc.accountId, loc.folder, [uid], target, validity);
      this.dropDetail(loc.accountId, loc.folder, uid);
      void this.refreshStatus(loc.accountId, [loc.folder, target]);
      const name = this.folders[loc.accountId]?.find((f) => f.path === target);
      toasts.success(tr(`Moved to ${name ? folderLabel(name) : target}`, `Movido a ${name ? folderLabel(name) : target}`));
    } catch (e) {
      this.restoreLocal(view, removed, revision, listGen);
      toasts.error(tr(`Could not move message: ${errorMessage(e)}`, `No se pudo mover el mensaje: ${errorMessage(e)}`));
    }
  }

  async saveAttachment(uid: number, index: number) {
    const loc = this.activeLocation;
    if (!loc || this.openIsCached) return;
    try {
      const path = await api.saveAttachment(loc.accountId, loc.folder, uid, index);
      if (path) toasts.success(tr(`Saved to ${path}`, `Guardado en ${path}`));
    } catch (e) {
      const msg = errorMessage(e);
      // Windows blocked it: its own wording says it all.
      if (msg.startsWith("Windows bloqueó")) toasts.error(msg);
      else toasts.error(tr(`Could not save attachment: ${msg}`, `No se pudo guardar el archivo adjunto: ${msg}`));
    }
  }

  /** Opens an attachment with the system default app (via a Mindy temp file). */
  async openAttachment(uid: number, index: number, size = 0) {
    const loc = this.activeLocation;
    if (!loc || this.openIsCached) return;
    const summary = this.find(this.openUid);
    const validity = summary?.accountId ? null : this.listValidity;
    const progress = size >= OPEN_PROGRESS_BYTES ? toasts.show("info", tr("Preparing attachment…", "Preparando el archivo adjunto…"), 60000) : null;
    try {
      await api.openAttachment(loc.accountId, loc.folder, uid, index, validity);
    } catch (e) {
      toasts.error(tr(`Could not open attachment: ${errorMessage(e)}`, `No se pudo abrir el archivo adjunto: ${errorMessage(e)}`));
    } finally {
      if (progress !== null) toasts.dismiss(progress);
    }
  }

  // ---------- Compose ----------

  startCompose(mode: "new" | "reply" | "replyAll" | "forward") {
    if (this.compose) return;
    if (mode !== "new" && this.openIsCached) return;
    const account = this.activeAccount ?? this.currentAccount ?? this.accounts[0];
    if (!account) {
      this.addAccountOpen = true;
      return;
    }
    if (mode === "new") {
      this.composeInline = false;
      this.compose = emptyDraft(account.id);
      return;
    }
    const detail = this.detail;
    if (!detail) return;
    this.composeInline = true;
    this.compose =
      mode === "forward" ? forwardDraft(account, detail) : replyDraft(account, detail, mode === "replyAll");
  }

  /** Moves the open inline composer to the modal one, which starts from `draft` (carrying the work in progress). */
  popOutCompose(draft: ComposeDraft) {
    this.composeInline = false;
    this.compose = draft;
  }

  /** Closes whichever composer is open. */
  closeCompose() {
    this.compose = null;
    this.composeInline = false;
  }

  /** Opens a server draft in the composer (its recipients, subject, body, identity, attachments). */
  async resumeDraft(accountId: string, uid: number) {
    if (this.compose) {
      toasts.info(tr("Close the message you are writing before opening a draft.", "Cierra el mensaje que estás redactando antes de abrir un borrador."));
      return;
    }
    try {
      // Remote images stay blocked until the user approves them, as in the reader.
      const detail = await api.getDraft(accountId, uid, false);
      if (this.compose) return;
      this.composeInline = false;
      this.compose = resumedDraft(accountId, detail);
    } catch (e) {
      toasts.error(tr(`Could not open the draft: ${errorMessage(e)}`, `No se pudo abrir el borrador: ${errorMessage(e)}`));
    }
  }

  /** The Drafts folder changed on the server; refresh what is on screen. */
  async draftsChanged(accountId: string) {
    const drafts = this.folders[accountId]?.find((f) => f.role === "drafts");
    if (!drafts) return;
    void this.refreshStatus(accountId, [drafts.path]);
    if (this.current?.accountId === accountId && this.current.folder === drafts.path) await this.refresh();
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
      this.signatureReplyDefaults = data.replyDefaults ?? data.defaults;
    } catch (e) {
      this.signaturesLoading = null;
      toasts.error(tr(`Could not load signatures: ${errorMessage(e)}`, `No se pudieron cargar las firmas: ${errorMessage(e)}`));
    }
  }

  /** The account's default signature for a new message, or for a reply/forward. */
  defaultSignature(accountId: string, kind: SignatureDefaultKind = "new"): Signature | null {
    const id = (kind === "reply" ? this.signatureReplyDefaults : this.signatureDefaults)[accountId];
    return this.signatures.find((s) => s.id === id) ?? null;
  }

  /** Saves a signature. The result carries the canonical HTML (images embedded) and any image failures. */
  async saveSignature(signature: Signature, skipImages?: string[]): Promise<SavedSignature> {
    const result = await api.saveSignature(signature, skipImages);
    const saved: Signature = { id: result.id, name: result.name, html: result.html };
    const i = this.signatures.findIndex((s) => s.id === saved.id);
    if (i >= 0) this.signatures[i] = saved;
    else this.signatures.push(saved);
    return result;
  }

  /** Embeds and optimizes the images of every saved signature, then refreshes the list. */
  async optimizeSignatures(): Promise<OptimizeSummary> {
    const summary = await api.optimizeSignatures();
    this.signatures = (await api.listSignatures()).signatures;
    return summary;
  }

  async deleteSignature(id: string) {
    await api.deleteSignature(id);
    this.signatures = this.signatures.filter((s) => s.id !== id);
    for (const [accountId, signatureId] of Object.entries(this.signatureDefaults)) {
      if (signatureId === id) delete this.signatureDefaults[accountId];
    }
    for (const [accountId, signatureId] of Object.entries(this.signatureReplyDefaults)) {
      if (signatureId === id) delete this.signatureReplyDefaults[accountId];
    }
  }

  /** Signature ids deleted but still restorable (the undo window). */
  pendingSignatureDeletes = $state<string[]>([]);

  /** Saved signatures without those waiting to be deleted. */
  get visibleSignatures(): Signature[] {
    return this.signatures.filter((s) => !this.pendingSignatureDeletes.includes(s.id));
  }

  /**
   * Hides a signature and deletes it for real after the undo window, unless
   * the toast's Undo is used. Its defaults are cleared by the real delete.
   */
  softDeleteSignature(signature: Signature, seconds = SIGNATURE_UNDO_SECONDS) {
    const id = signature.id;
    if (this.pendingSignatureDeletes.includes(id)) return;
    this.pendingSignatureDeletes.push(id);
    const release = () => {
      this.pendingSignatureDeletes = this.pendingSignatureDeletes.filter((p) => p !== id);
    };
    // The timer is ours, not the toast's: dismissing the toast must not strand the delete.
    const timer = setTimeout(() => {
      this.deleteSignature(id).then(release, (e) => {
        release();
        toasts.error(tr(`Could not delete signature: ${errorMessage(e)}`, `No se pudo eliminar la firma: ${errorMessage(e)}`));
      });
    }, seconds * 1000);
    toasts.countdown(
      () => tr(`Deleted “${signature.name}”`, `Se eliminó “${signature.name}”`),
      seconds,
      { label: tr("Undo", "Deshacer"), run: () => { clearTimeout(timer); release(); } },
    );
  }

  async setDefaultSignature(accountId: string, signatureId: string | null, kind: SignatureDefaultKind) {
    await api.setDefaultSignature(accountId, signatureId, kind);
    const map = kind === "reply" ? this.signatureReplyDefaults : this.signatureDefaults;
    if (signatureId) map[accountId] = signatureId;
    else delete map[accountId];
  }

  async send(
    draft: ComposeDraft,
    recipients: { to: string[]; cc: string[]; bcc: string[] },
    content: { html: string; text: string; attachments: { path: string }[]; forward: ForwardAttachments | null },
    identityId: string | null = null,
    saved: DraftRef | null = null,
  ) {
    // The copy of a sent message goes to Sent; ask for it before sending, never after.
    if (!(await this.ensureRole(draft.accountId, "sent"))) throw new RolePromptCancelled("sent");
    await api.sendMessage({
      accountId: draft.accountId,
      identityId,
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
      draft: saved,
    });
    toasts.success(tr("Message sent", "Mensaje enviado"));
    if (saved !== null) void this.draftsChanged(draft.accountId);
    if ((draft.mode === "reply" || draft.mode === "replyAll") && this.detail) {
      const m = this.find(this.openUid);
      if (m) m.answered = true;
    }
  }
}

export const mail = new MailStore();
