// Accounts, folders, unread counts, live mail events and the special-folder questions.
import { api, onMailEvents } from "../api";
import { userMessage } from "../errors";
import { t } from "#lib/i18n";
import { toasts } from "../toast.svelte";
import { inOrder } from "../accounts-settings";
import { isInbox } from "../format";
import { applyWatcherStatus, type Account, type Address, type Folder, type FolderSnapshot, type FolderStatusEvent, type RateLimitEvent, type SpecialFolders, type SpecialRole, type WatcherStatusEvent } from "../types";
import { applyRateLimitEvent } from "../rate-limit";
import { folderForRole, withRolePrompt } from "../special-folders";
import type { AccountsStore } from "../stores/accounts.svelte";
import type { ComposeStore } from "../stores/compose.svelte";
import type { ListStore, UnifiedView } from "../stores/list.svelte";
import type { PrefsStore } from "../stores/prefs.svelte";
import type { ReaderStore } from "../stores/reader.svelte";
import type { UiStore } from "../stores/ui.svelte";
import type { UndoMoveStack } from "../undo-move";

/** What the accounts and folders flow reads and writes: its stores, and the flows it hands work to. */
export interface AccountsContext {
  readonly accounts: AccountsStore;
  readonly list: ListStore;
  readonly reader: ReaderStore;
  readonly composer: ComposeStore;
  readonly prefs: PrefsStore;
  readonly ui: UiStore;
  readonly undoMoves: UndoMoveStack;
  ensureSignatures(): Promise<void>;
  dropJunkImageDetails(accountId: string): void;
  loadList(showCached?: boolean, merge?: boolean): Promise<void>;
  refreshUnifiedAccount(accountId: string): Promise<void>;
  resetList(): void;
  selectFolder(accountId: string, folder: string): Promise<void>;
  selectUnified(view?: UnifiedView): Promise<void>;
  refreshStatus(accountId: string, paths?: string[]): Promise<void>;
  syncTaskbarBadge(): void;
  askForRole(accountId: string, role: SpecialRole): Promise<boolean>;
  watcherStatus(event: WatcherStatusEvent): void;
  rateLimitChanged(event: RateLimitEvent): void;
}

export async function init(s: AccountsContext) {
  await loadAccounts(s);
  void s.ensureSignatures();
  void startMailEvents(s);
  if (typeof api.rateLimitedAccounts === "function") {
    void api.rateLimitedAccounts().then((limits) => { s.accounts.rateLimited = limits; }, () => {});
  }
  void api.getNotificationsEnabled().then((enabled) => (s.prefs.notificationsEnabled = enabled), () => {});
  void api.getNotificationSound().then((enabled) => (s.prefs.notificationSound = enabled), () => {});
  if (typeof api.getListAuthenticityMarker === "function") {
    void api.getListAuthenticityMarker().then((enabled) => (s.prefs.listAuthenticityMarker = enabled), () => {});
  }
  if (typeof api.getGeneralSettings === "function") {
    await api.getGeneralSettings().then((g) => { s.prefs.conversations = g.conversations; }, () => {});
  }
  const first = s.accounts.items[0];
  if (first) await expandAndOpenInbox(s, first.id);
}

/** Addresses learned from loaded messages only, scoped to the account and session. */
/** Anything with addresses: a list row, a server row or an opened message. */
export interface Addressed {
  from: Address[];
  to: Address[];
  cc?: Address[];
  replyTo?: Address[];
}

export function rememberRecipients(s: AccountsContext, accountId: string, messages: Addressed[]) {
  const addresses = s.accounts.recipientMemory[accountId] ?? [];
  const known = new Set(addresses.map((a) => a.email.trim().toLowerCase()));
  for (const message of messages) {
    const all: Address[] = [...message.from, ...message.to, ...(message.cc ?? []), ...(message.replyTo ?? [])];
    for (const address of all) {
      const key = address.email.trim().toLowerCase();
      if (key && !known.has(key)) {
        known.add(key);
        addresses.push({ ...address });
      }
    }
  }
  s.accounts.recipientMemory[accountId] = addresses;
}

// ---------- Unread counts, notifications, live updates ----------

/** Reads unread counts for folders; badges are best effort, errors are ignored. */
export async function refreshStatus(s: AccountsContext, accountId: string, paths: string[] = ["INBOX"]) {
  try {
    const results = await api.folderStatus(accountId, paths);
    if (!s.accounts.items.some((a) => a.id === accountId)) return;
    const known = (s.accounts.status[accountId] ??= {});
    for (const r of results) known[r.path] = r;
    s.syncTaskbarBadge();
  } catch {
    /* the next event or refresh tries again */
  }
}

/** Applies an INBOX status pushed by a background watcher (avoids redundant boot STATUS calls). */
export function folderStatusReceived(s: AccountsContext, event: FolderStatusEvent) {
  if (!s.accounts.items.some((a) => a.id === event.accountId)) return;
  const known = (s.accounts.status[event.accountId] ??= {});
  known[event.status.path] = event.status;
  s.syncTaskbarBadge();
}

async function startMailEvents(s: AccountsContext) {
  if (s.list.unlistenMail) return;
  s.list.unlistenMail = await onMailEvents({
    changed: (e) => mailChanged(s, e.accountId, e.folder),
    fresh: (e) => void s.refreshStatus(e.accountId),
    status: (e) => s.watcherStatus(e),
    folderStatus: (e) => folderStatusReceived(s, e),
    rateLimit: (e) => s.rateLimitChanged(e),
  });
}

/** A watcher connected or failed; failures show as a warning on the account. */
export function watcherStatus(s: AccountsContext, event: WatcherStatusEvent) {
  s.accounts.watcherErrors = applyWatcherStatus(s.accounts.watcherErrors, event);
}

/** An account entered or exited provider rate-limiting (clears after a successful IMAP command). */
export function rateLimitChanged(s: AccountsContext, event: RateLimitEvent) {
  s.accounts.rateLimited = applyRateLimitEvent(s.accounts.rateLimited, event);
}

/** A watcher saw a change: update badges and, when it is on screen, the list. */
export function mailChanged(s: AccountsContext, accountId: string, folder: string) {
  void s.refreshStatus(accountId, [folder]);
  const unifiedAll = s.list.unified && s.list.unifiedView === "all";
  const visible = s.list.unified ? folder.toUpperCase() === "INBOX" : s.list.current?.accountId === accountId && s.list.current.folder === folder;
  if (!visible || s.list.searchActive) return;
  if (unifiedAll) s.list.pendingRefreshAccounts.add(accountId);
  clearTimeout(s.list.refreshTimer);
  // Several events often arrive together (EXISTS, then flags).
  s.list.refreshTimer = setTimeout(() => {
    if (s.list.listLoading && !s.list.messages.length) return;
    if (s.list.unified && s.list.unifiedView === "all") {
      const ids = [...s.list.pendingRefreshAccounts];
      s.list.pendingRefreshAccounts.clear();
      for (const id of ids) void s.refreshUnifiedAccount(id);
      return;
    }
    void s.loadList(false, true);
  }, 300);
}

// ---------- Accounts ----------

export async function loadAccounts(s: AccountsContext) {
  s.accounts.error = null;
  try {
    s.accounts.items = await api.listAccounts();
  } catch (e) {
    s.accounts.error = userMessage(e);
  } finally {
    s.accounts.loaded = true;
  }
}

const MAX_VISIBLE_STATUS = 12;

/** Top-level visible selectable folders of an expanded account, capped so boot never bursts 60 STATUS calls. */
function visibleTopLevelPaths(folders: Folder[], activePath: string): string[] {
  const out: string[] = [activePath];
  const seen = new Set([activePath.toUpperCase()]);
  for (const f of folders) {
    if (!f.selectable || seen.has(f.path.toUpperCase())) continue;
    if (f.delimiter && f.path.includes(f.delimiter)) continue;
    seen.add(f.path.toUpperCase());
    out.push(f.path);
    if (out.length >= MAX_VISIBLE_STATUS) break;
  }
  return out;
}

export async function expandAndOpenInbox(s: AccountsContext, accountId: string) {
  s.accounts.expanded[accountId] = true;
  const foldersPromise = loadFolders(s, accountId);
  const inboxPromise = s.selectFolder(accountId, "INBOX");
  const epoch = s.list.viewEpoch;
  const [folders] = await Promise.all([foldersPromise, inboxPromise]);
  if (s.list.viewEpoch !== epoch) return;
  const inbox = folders.find(isInbox) ?? folders.find((f) => f.selectable);
  if (inbox && inbox.path.toUpperCase() !== "INBOX") {
    const switched = s.selectFolder(accountId, inbox.path);
    const after = s.list.viewEpoch;
    await switched;
    if (s.list.viewEpoch !== after) return;
  }
  if (s.list.listError || s.list.syncError) return;
  const activePath = inbox && inbox.path.toUpperCase() !== "INBOX" ? inbox.path : "INBOX";
  const missing = visibleTopLevelPaths(folders, activePath).filter((p) => !s.accounts.status[accountId]?.[p]);
  if (missing.length) {
    void s.refreshStatus(accountId, missing);
  }
}

/** The account row in the sidebar: a collapsed account opens and shows its Inbox; an open one collapses. */
export async function clickAccount(s: AccountsContext, accountId: string) {
  if (s.accounts.expanded[accountId]) {
    s.accounts.expanded[accountId] = false;
    return;
  }
  await expandAndOpenInbox(s, accountId);
}

export async function loadFolders(s: AccountsContext, accountId: string): Promise<Folder[]> {
  const token = s.accounts.startFolderLoad(accountId);
  s.accounts.foldersLoading[accountId] = true;
  s.accounts.foldersError[accountId] = null;
  try {
    const list = await api.listFolders(accountId);
    if (!s.accounts.isCurrentFolderLoad(accountId, token)) return [];
    s.accounts.folders[accountId] = list;
    s.dropJunkImageDetails(accountId);
    return list;
  } catch (e) {
    if (!s.accounts.isCurrentFolderLoad(accountId, token)) return [];
    s.accounts.foldersError[accountId] = userMessage(e);
    return [];
  } finally {
    if (s.accounts.isCurrentFolderLoad(accountId, token)) s.accounts.foldersLoading[accountId] = false;
  }
}

/** Loads the folders of every account that has none yet (the Move menus list all accounts). */
export function loadMissingFolders(s: AccountsContext) {
  for (const account of s.accounts.items) {
    if (!s.accounts.folders[account.id] && !s.accounts.foldersLoading[account.id]) void loadFolders(s, account.id);
  }
}

/** The resolved role of a loaded folder (null when it has none or is not loaded). */
export function folderRole(s: AccountsContext, accountId: string, folder: string): string | null {
  return s.accounts.folder(accountId, folder)?.role ?? null;
}

export async function accountAdded(s: AccountsContext, account: Account) {
  if (!s.accounts.items.some((a) => a.id === account.id)) s.accounts.items.push(account);
  toasts.success(t("mail.account.added", { email: account.email }));
  await expandAndOpenInbox(s, account.id);
}

/** Replaces the accounts with a saved edit (name, servers) without touching the order. */
export function accountUpdated(s: AccountsContext, account: Account) {
  s.accounts.items = s.accounts.items.map((a) => (a.id === account.id ? account : a));
}

/** Saves a new account order; the sidebar, unified lists and pickers follow `s.accounts.items`. */
/** Shows the new order at once (a drag drops the row where it was released); a failed save puts the old order back. */
export async function reorderAccounts(s: AccountsContext, ids: string[]) {
  const before = s.accounts.items.map((a) => a.id);
  s.accounts.items = inOrder(s.accounts.items, ids);
  try {
    const saved = await api.reorderAccounts(ids);
    s.accounts.items = inOrder(s.accounts.items, saved.map((a) => a.id));
  } catch (error) {
    s.accounts.items = inOrder(s.accounts.items, before);
    throw error;
  }
}

export async function removeAccount(s: AccountsContext, accountId: string) {
  const account = s.accounts.find(accountId);
  try {
    await api.removeAccount(accountId);
  } catch (e) {
    // The account may be gone even though its local index file could not be deleted.
    await loadAccounts(s);
    if (s.accounts.items.some((a) => a.id === accountId)) {
      toasts.error(t("mail.account.removeFailed", { reason: userMessage(e) }));
      return;
    }
    toasts.error(t("mail.account.indexDeleteFailed"));
  }
  s.accounts.remove(accountId);
  s.syncTaskbarBadge();
  s.reader.dropDetailsWhere((ref) => ref.accountId === accountId);
  s.composer.discardFor(accountId);
  s.prefs.discardAccount(accountId);
  s.undoMoves.clearAccount(accountId);
  if (s.list.unified) {
    if (s.accounts.items.length >= 2) await s.selectUnified(s.list.unifiedView);
    else {
      const next = s.accounts.items[0];
      if (next) await expandAndOpenInbox(s, next.id);
      else {
        s.list.unified = false;
        s.resetList();
      }
    }
  } else if (s.list.current?.accountId === accountId) {
    s.list.current = null;
    s.resetList();
    const next = s.accounts.items[0];
    if (next) await expandAndOpenInbox(s, next.id);
  }
  if (account) toasts.success(t("mail.account.removed", { email: account.email }));
}

// ---------- Folder management ----------

export async function createFolder(s: AccountsContext, accountId: string, name: string) {
  await api.createFolder(accountId, name);
  await loadFolders(s, accountId);
}

/** A folder (and its subfolders) changed or went away: forget its bodies and leave it when it was open. */
function clearChangedFolder(s: AccountsContext, accountId: string, folder: string, delimiter: string | null) {
  const inTree = (path: string) => path === folder || (!!delimiter && path.startsWith(folder + delimiter));
  s.reader.dropDetailsWhere((ref) => ref.accountId === accountId && inTree(ref.folder));
  if (!s.list.unified && s.list.current?.accountId === accountId && inTree(s.list.current.folder)) {
    s.list.current = null;
    s.list.searchActive = false;
    s.list.searchQuery = "";
    s.resetList();
  }
}

function delimiterOf(s: AccountsContext, accountId: string, folder: string) {
  return s.accounts.folders[accountId]?.find((f) => f.path === folder)?.delimiter ?? null;
}

export async function renameFolder(s: AccountsContext, accountId: string, folder: string, name: string) {
  const delimiter = delimiterOf(s, accountId, folder);
  await api.renameFolder(accountId, folder, name);
  clearChangedFolder(s, accountId, folder, delimiter);
  await loadFolders(s, accountId);
}

export async function deleteFolder(s: AccountsContext, accountId: string, folder: string) {
  const delimiter = delimiterOf(s, accountId, folder);
  await api.deleteFolder(accountId, folder);
  clearChangedFolder(s, accountId, folder, delimiter);
  await loadFolders(s, accountId);
}

export async function moveFolder(s: AccountsContext, accountId: string, folder: string, parent: string | null) {
  const delimiter = delimiterOf(s, accountId, folder);
  await api.moveFolder(accountId, folder, parent);
  clearChangedFolder(s, accountId, folder, delimiter);
  await loadFolders(s, accountId);
}

/** Empties a Trash/Junk folder; `snapshot` is what the user confirmed: its generation and highest UID bound the deletion. */
export async function emptyFolder(s: AccountsContext, accountId: string, folder: string, snapshot: FolderSnapshot): Promise<number> {
  const count = await api.emptyFolder({ accountId, folder, uidValidity: snapshot.uidValidity }, snapshot.maxUid);
  s.reader.dropDetailsWhere((ref) => ref.accountId === accountId && ref.folder === folder);
  await s.refreshStatus(accountId, [folder]);
  if (!s.list.unified && s.list.current?.accountId === accountId && s.list.current.folder === folder) await s.selectFolder(accountId, folder);
  return count;
}

export async function markFolderRead(s: AccountsContext, accountId: string, folder: string): Promise<number> {
  // Not destructive, so it names no generation: the server marks what is in the folder now.
  const count = await api.markFolderRead(accountId, folder);
  await s.refreshStatus(accountId, [folder]);
  if (!s.list.unified && s.list.current?.accountId === accountId && s.list.current.folder === folder) await s.selectFolder(accountId, folder);
  return count;
}

// ---------- Special folders ----------

export function openSpecialFolders(s: AccountsContext, accountId: string, focus: SpecialRole | null = null) {
  s.ui.openSpecialDialog({ accountId, focus, asking: false, resolve: null });
}

/** Asks which folder is `role`; true once the user saved a choice, false when cancelled. */
export function askForRole(s: AccountsContext, accountId: string, role: SpecialRole): Promise<boolean> {
  return new Promise((resolve) => {
    s.ui.openSpecialDialog({ accountId, focus: role, asking: true, resolve });
  });
}

export function closeSpecialFolders(s: AccountsContext, saved: boolean) {
  s.ui.closeSpecialDialog(saved);
}

/** Saves an account's manual special-folder mapping and refreshes its folders (their roles change). */
export async function saveSpecialFolders(s: AccountsContext, accountId: string, mapping: SpecialFolders) {
  await api.setSpecialFolders(accountId, mapping);
  const account = s.accounts.find(accountId);
  if (account) account.specialFolders = { ...mapping };
  await loadFolders(s, accountId);
}

/** Runs an account action; if a special folder is unresolved, asks the user and retries once. */
export function withRole<T>(s: AccountsContext, accountId: string, run: () => Promise<T>): Promise<T> {
  return withRolePrompt(run, (role) => s.askForRole(accountId, role));
}

/**
 * Before an action that needs `role`: true when the account has that folder, or the user just chose
 * it; false when they cancelled. Folders that cannot be loaded (or, with `load` false, are not
 * loaded yet) do not block: the action itself then reports the unresolved role and the user is asked then.
 */
export async function ensureRole(s: AccountsContext, accountId: string, role: SpecialRole, load = true): Promise<boolean> {
  if (load && !s.accounts.folders[accountId]) await loadFolders(s, accountId);
  const folders = s.accounts.folders[accountId];
  if (!folders || folderForRole(folders, role)) return true;
  return s.askForRole(accountId, role);
}
