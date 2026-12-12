// Accounts, folders, unread counts, live mail events and the special-folder questions.
import { api, onMailEvents } from "../api";
import { userMessage } from "../errors";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { inOrder } from "../accounts-settings";
import { isInbox } from "../format";
import { applyWatcherStatus, type Account, type Address, type Folder, type FolderSnapshot, type SpecialFolders, type SpecialRole, type WatcherStatusEvent } from "../types";
import { folderForRole, withRolePrompt } from "../special-folders";
import type { MailStore } from "../store.svelte";
import { dropDetailsWhere, dropJunkImageDetails } from "./reader";
import { loadList, resetList, selectFolder, selectUnified } from "./list";

export async function init(s: MailStore) {
  await loadAccounts(s);
  void s.ensureSignatures();
  void startMailEvents(s);
  void api.getNotificationsEnabled().then((enabled) => (s.notificationsEnabled = enabled), () => {});
  void api.getNotificationSound().then((enabled) => (s.notificationSound = enabled), () => {});
  for (const account of s.accounts) void refreshStatus(s, account.id);
  const first = s.accounts[0];
  if (first) await expandAndOpenInbox(s, first.id);
}

/** Addresses learned from loaded messages only, scoped to the account and session. */
/** Anything with addresses: a list row, a server row or an opened message. */
interface Addressed {
  from: Address[];
  to: Address[];
  cc?: Address[];
  replyTo?: Address[];
}

export function rememberRecipients(s: MailStore, accountId: string, messages: Addressed[]) {
  const addresses = s.recipientMemory[accountId] ?? [];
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
  s.recipientMemory[accountId] = addresses;
}

// ---------- Unread counts, notifications, live updates ----------

/** Reads unread counts for folders; badges are best effort, errors are ignored. */
export async function refreshStatus(s: MailStore, accountId: string, paths: string[] = ["INBOX"]) {
  try {
    const results = await api.folderStatus(accountId, paths);
    if (!s.accounts.some((a) => a.id === accountId)) return;
    const known = (s.status[accountId] ??= {});
    for (const r of results) known[r.path] = r;
    s.syncTaskbarBadge();
  } catch {
    /* the next event or refresh tries again */
  }
}

async function startMailEvents(s: MailStore) {
  if (s.unlistenMail) return;
  s.unlistenMail = await onMailEvents({
    changed: (e) => mailChanged(s, e.accountId, e.folder),
    fresh: (e) => void s.refreshStatus(e.accountId),
    status: (e) => s.watcherStatus(e),
  });
}

/** A watcher connected or failed; failures show as a warning on the account. */
export function watcherStatus(s: MailStore, event: WatcherStatusEvent) {
  s.watcherErrors = applyWatcherStatus(s.watcherErrors, event);
}

/** A watcher saw a change: update badges and, when it is on screen, the list. */
export function mailChanged(s: MailStore, accountId: string, folder: string) {
  void s.refreshStatus(accountId, [folder]);
  const visible = s.unified ? folder.toUpperCase() === "INBOX" : s.current?.accountId === accountId && s.current.folder === folder;
  if (!visible || s.searchActive) return;
  clearTimeout(s.refreshTimer);
  // Several events often arrive together (EXISTS, then flags).
  s.refreshTimer = setTimeout(() => void loadList(s, false, true), 300);
}

// ---------- Accounts ----------

export async function loadAccounts(s: MailStore) {
  s.accountsError = null;
  try {
    s.accounts = await api.listAccounts();
  } catch (e) {
    s.accountsError = userMessage(e);
  } finally {
    s.accountsLoaded = true;
  }
}

export async function expandAndOpenInbox(s: MailStore, accountId: string) {
  s.expanded[accountId] = true;
  const folders = await loadFolders(s, accountId);
  const inbox = folders.find(isInbox) ?? folders.find((f) => f.selectable);
  if (inbox) await s.selectFolder(accountId, inbox.path);
}

/** The account row in the sidebar: a collapsed account opens and shows its Inbox; an open one collapses. */
export async function clickAccount(s: MailStore, accountId: string) {
  if (s.expanded[accountId]) {
    s.expanded[accountId] = false;
    return;
  }
  await expandAndOpenInbox(s, accountId);
}

export async function loadFolders(s: MailStore, accountId: string): Promise<Folder[]> {
  s.foldersLoading[accountId] = true;
  s.foldersError[accountId] = null;
  try {
    const list = await api.listFolders(accountId);
    s.folders[accountId] = list;
    dropJunkImageDetails(s, accountId);
    void s.refreshStatus(accountId, list.filter((f) => f.selectable).map((f) => f.path).slice(0, 60));
    return list;
  } catch (e) {
    s.foldersError[accountId] = userMessage(e);
    return [];
  } finally {
    s.foldersLoading[accountId] = false;
  }
}

/** Loads the folders of every account that has none yet (the Move menus list all accounts). */
export function loadMissingFolders(s: MailStore) {
  for (const account of s.accounts) {
    if (!s.folders[account.id] && !s.foldersLoading[account.id]) void loadFolders(s, account.id);
  }
}

/** The resolved role of a loaded folder (null when it has none or is not loaded). */
export function folderRole(s: MailStore, accountId: string, folder: string): string | null {
  return s.folders[accountId]?.find((f) => f.path === folder)?.role ?? null;
}

export async function accountAdded(s: MailStore, account: Account) {
  if (!s.accounts.some((a) => a.id === account.id)) s.accounts.push(account);
  toasts.success(tr(`Added ${account.email}`, `Se agregó ${account.email}`));
  await expandAndOpenInbox(s, account.id);
}

/** Replaces the accounts with a saved edit (name, servers) without touching the order. */
export function accountUpdated(s: MailStore, account: Account) {
  s.accounts = s.accounts.map((a) => (a.id === account.id ? account : a));
}

/** Saves a new account order; the sidebar, unified lists and pickers follow `s.accounts`. */
/** Shows the new order at once (a drag drops the row where it was released); a failed save puts the old order back. */
export async function reorderAccounts(s: MailStore, ids: string[]) {
  const before = s.accounts.map((a) => a.id);
  s.accounts = inOrder(s.accounts, ids);
  try {
    const saved = await api.reorderAccounts(ids);
    s.accounts = inOrder(s.accounts, saved.map((a) => a.id));
  } catch (error) {
    s.accounts = inOrder(s.accounts, before);
    throw error;
  }
}

export async function removeAccount(s: MailStore, accountId: string) {
  const account = s.accounts.find((a) => a.id === accountId);
  try {
    await api.removeAccount(accountId);
  } catch (e) {
    // The account may be gone even though its local index file could not be deleted.
    await loadAccounts(s);
    if (s.accounts.some((a) => a.id === accountId)) {
      toasts.error(tr(`Could not remove account: ${userMessage(e)}`, `No se pudo eliminar la cuenta: ${userMessage(e)}`));
      return;
    }
    toasts.error(tr("The account was removed, but its local header index could not be deleted; it will be retried at startup.", "La cuenta se eliminó, pero no se pudo borrar su índice local de cabeceras; se reintentará al iniciar."));
  }
  s.accounts = s.accounts.filter((a) => a.id !== accountId);
  delete s.folders[accountId];
  delete s.recipientMemory[accountId];
  delete s.status[accountId];
  s.syncTaskbarBadge();
  delete s.expanded[accountId];
  dropDetailsWhere(s, (ref) => ref.accountId === accountId);
  if (s.compose?.accountId === accountId) s.compose = null;
  delete s.signatureDefaults[accountId];
  delete s.signatureReplyDefaults[accountId];
  if (s.unified) {
    if (s.accounts.length >= 2) await selectUnified(s, s.unifiedView);
    else {
      const next = s.accounts[0];
      if (next) await expandAndOpenInbox(s, next.id);
      else {
        s.unified = false;
        resetList(s);
      }
    }
  } else if (s.current?.accountId === accountId) {
    s.current = null;
    resetList(s);
    const next = s.accounts[0];
    if (next) await expandAndOpenInbox(s, next.id);
  }
  if (account) toasts.success(tr(`Removed ${account.email}`, `Se eliminó ${account.email}`));
}

// ---------- Folder management ----------

export async function createFolder(s: MailStore, accountId: string, name: string) {
  await api.createFolder(accountId, name);
  await loadFolders(s, accountId);
}

/** A folder (and its subfolders) changed or went away: forget its bodies and leave it when it was open. */
function clearChangedFolder(s: MailStore, accountId: string, folder: string, delimiter: string | null) {
  const inTree = (path: string) => path === folder || (!!delimiter && path.startsWith(folder + delimiter));
  dropDetailsWhere(s, (ref) => ref.accountId === accountId && inTree(ref.folder));
  if (!s.unified && s.current?.accountId === accountId && inTree(s.current.folder)) {
    s.current = null;
    s.searchActive = false;
    s.searchQuery = "";
    resetList(s);
  }
}

function delimiterOf(s: MailStore, accountId: string, folder: string) {
  return s.folders[accountId]?.find((f) => f.path === folder)?.delimiter ?? null;
}

export async function renameFolder(s: MailStore, accountId: string, folder: string, name: string) {
  const delimiter = delimiterOf(s, accountId, folder);
  await api.renameFolder(accountId, folder, name);
  clearChangedFolder(s, accountId, folder, delimiter);
  await loadFolders(s, accountId);
}

export async function deleteFolder(s: MailStore, accountId: string, folder: string) {
  const delimiter = delimiterOf(s, accountId, folder);
  await api.deleteFolder(accountId, folder);
  clearChangedFolder(s, accountId, folder, delimiter);
  await loadFolders(s, accountId);
}

export async function moveFolder(s: MailStore, accountId: string, folder: string, parent: string | null) {
  const delimiter = delimiterOf(s, accountId, folder);
  await api.moveFolder(accountId, folder, parent);
  clearChangedFolder(s, accountId, folder, delimiter);
  await loadFolders(s, accountId);
}

/** Empties a Trash/Junk folder; `snapshot` is what the user confirmed: its generation and highest UID bound the deletion. */
export async function emptyFolder(s: MailStore, accountId: string, folder: string, snapshot: FolderSnapshot): Promise<number> {
  const count = await api.emptyFolder({ accountId, folder, uidValidity: snapshot.uidValidity }, snapshot.maxUid);
  dropDetailsWhere(s, (ref) => ref.accountId === accountId && ref.folder === folder);
  await s.refreshStatus(accountId, [folder]);
  if (!s.unified && s.current?.accountId === accountId && s.current.folder === folder) await selectFolder(s, accountId, folder);
  return count;
}

export async function markFolderRead(s: MailStore, accountId: string, folder: string): Promise<number> {
  // Not destructive, so it names no generation: the server marks what is in the folder now.
  const count = await api.markFolderRead(accountId, folder);
  await s.refreshStatus(accountId, [folder]);
  if (!s.unified && s.current?.accountId === accountId && s.current.folder === folder) await selectFolder(s, accountId, folder);
  return count;
}

// ---------- Special folders ----------

export function openSpecialFolders(s: MailStore, accountId: string, focus: SpecialRole | null = null) {
  closeSpecialFolders(s, false);
  s.specialDialog = { accountId, focus, asking: false, resolve: null };
}

/** Asks which folder is `role`; true once the user saved a choice, false when cancelled. */
export function askForRole(s: MailStore, accountId: string, role: SpecialRole): Promise<boolean> {
  closeSpecialFolders(s, false);
  return new Promise((resolve) => {
    s.specialDialog = { accountId, focus: role, asking: true, resolve };
  });
}

export function closeSpecialFolders(s: MailStore, saved: boolean) {
  const dialog = s.specialDialog;
  s.specialDialog = null;
  dialog?.resolve?.(saved);
}

/** Saves an account's manual special-folder mapping and refreshes its folders (their roles change). */
export async function saveSpecialFolders(s: MailStore, accountId: string, mapping: SpecialFolders) {
  await api.setSpecialFolders(accountId, mapping);
  const account = s.accounts.find((a) => a.id === accountId);
  if (account) account.specialFolders = { ...mapping };
  await loadFolders(s, accountId);
}

/** Runs an account action; if a special folder is unresolved, asks the user and retries once. */
export function withRole<T>(s: MailStore, accountId: string, run: () => Promise<T>): Promise<T> {
  return withRolePrompt(run, (role) => s.askForRole(accountId, role));
}

/**
 * Before an action that needs `role`: true when the account has that folder, or the user just chose
 * it; false when they cancelled. Folders that cannot be loaded (or, with `load` false, are not
 * loaded yet) do not block: the action itself then reports the unresolved role and the user is asked then.
 */
export async function ensureRole(s: MailStore, accountId: string, role: SpecialRole, load = true): Promise<boolean> {
  if (load && !s.folders[accountId]) await loadFolders(s, accountId);
  const folders = s.folders[accountId];
  if (!folders || folderForRole(folders, role)) return true;
  return s.askForRole(accountId, role);
}
