// The accounts, their folders, unread counts and the per-account state the sidebar shows (expanded,
// loading and error, watcher failures), plus the addresses remembered for the composer. Every
// per-account entry is keyed by account id; `remove` is the one place an account leaves them all.
// The flows that load and change them live in mail/accounts.ts.
import type { Account, Address, Folder, FolderStatus } from "../types";

export class AccountsStore {
  /** The accounts in sidebar order. */
  items = $state<Account[]>([]);
  loaded = $state(false);
  error = $state<string | null>(null);

  folders = $state<Record<string, Folder[]>>({});
  foldersLoading = $state<Record<string, boolean>>({});
  foldersError = $state<Record<string, string | null>>({});
  expanded = $state<Record<string, boolean>>({});

  /** Unread counts from IMAP STATUS: account id -> folder path -> status. */
  status = $state<Record<string, Record<string, FolderStatus>>>({});
  /** Accounts whose background mail watcher is failing, with the error. */
  watcherErrors = $state<Record<string, string>>({});
  /** Accounts currently rate-limited by their provider, mapped to retry epoch ms. */
  rateLimited = $state<Record<string, number>>({});
  /** Addresses learned from loaded messages only, scoped to the account and session. */
  recipientMemory = $state<Record<string, Address[]>>({});
  /** Per-account generation bumped on each folder load and on removal; stale loads are discarded. */
  private folderTokens: Record<string, number> = {};

  /** Starts a folder load for `accountId` and returns its token. */
  startFolderLoad(accountId: string): number {
    const token = (this.folderTokens[accountId] ?? 0) + 1;
    this.folderTokens[accountId] = token;
    return token;
  }

  /** True while `token` is still the latest folder load for `accountId` and the account was not removed since. */
  isCurrentFolderLoad(accountId: string, token: number): boolean {
    return this.folderTokens[accountId] === token;
  }

  /** Unread messages across every account's INBOX. */
  get unifiedUnseen() {
    return this.items.reduce((n, a) => n + this.unseenOf(a.id, "INBOX"), 0);
  }

  unseenOf(accountId: string, path: string) {
    return this.status[accountId]?.[path]?.unseen ?? 0;
  }

  /** The account with this id, or null (also for a missing id). */
  find(id: string | null | undefined): Account | null {
    if (id == null) return null;
    return this.items.find((a) => a.id === id) ?? null;
  }

  /** A loaded folder of an account, or null when it is not loaded or does not exist. */
  folder(accountId: string, path: string): Folder | null {
    return this.folders[accountId]?.find((f) => f.path === path) ?? null;
  }

  /** Removes an account from the list and clears every per-account entry the store keeps for it. */
  remove(accountId: string) {
    this.items = this.items.filter((a) => a.id !== accountId);
    // Invalidate any in-flight loadFolders for this account (even if the same id is ever re-added).
    this.folderTokens[accountId] = (this.folderTokens[accountId] ?? 0) + 1;
    delete this.folders[accountId];
    delete this.foldersLoading[accountId];
    delete this.foldersError[accountId];
    delete this.expanded[accountId];
    delete this.status[accountId];
    delete this.watcherErrors[accountId];
    delete this.rateLimited[accountId];
    delete this.recipientMemory[accountId];
  }
}
