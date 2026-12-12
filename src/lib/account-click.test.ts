import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { resetStore } from "./test-support";
import type { Account, Folder } from "./types";

const folders: Folder[] = [
  { path: "Archive", name: "Archive", delimiter: "/", role: "archive", selectable: true },
  { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
] as Folder[];

describe("clicking an account in the sidebar", () => {
  beforeEach(() => {
    resetStore(mail);
    vi.restoreAllMocks();
    vi.spyOn(api, "listFolders").mockResolvedValue(folders);
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
  });

  it("a collapsed account expands and shows its Inbox in one click", async () => {
    const select = vi.spyOn(mail, "selectFolder").mockResolvedValue();
    await mail.clickAccount("a");
    expect(mail.accounts.expanded.a).toBe(true);
    expect(select).toHaveBeenCalledExactlyOnceWith("a", "INBOX");
  });

  it("an expanded account collapses and keeps the folder that is shown", async () => {
    mail.accounts.expanded.a = true;
    const select = vi.spyOn(mail, "selectFolder").mockResolvedValue();
    await mail.clickAccount("a");
    expect(mail.accounts.expanded.a).toBe(false);
    expect(select).not.toHaveBeenCalled();
  });
});

describe("reordering accounts", () => {
  const account = (id: string) => ({ id, email: `${id}@x.test`, displayName: id }) as Account;

  beforeEach(() => {
    resetStore(mail);
    vi.restoreAllMocks();
    mail.accounts.items = [account("a"), account("b"), account("c")];
  });

  it("shows the new order at once, before the save answers", async () => {
    let answer!: (v: Account[]) => void;
    vi.spyOn(api, "reorderAccounts").mockReturnValue(new Promise((r) => (answer = r)));
    const saving = mail.reorderAccounts(["c", "a", "b"]);
    expect(mail.accounts.items.map((a) => a.id)).toEqual(["c", "a", "b"]);
    answer([account("c"), account("a"), account("b")]);
    await saving;
    expect(mail.accounts.items.map((a) => a.id)).toEqual(["c", "a", "b"]);
  });

  it("puts the old order back when the save fails, and reports it", async () => {
    vi.spyOn(api, "reorderAccounts").mockRejectedValue(new Error("disk full"));
    await expect(mail.reorderAccounts(["c", "a", "b"])).rejects.toThrow("disk full");
    expect(mail.accounts.items.map((a) => a.id)).toEqual(["a", "b", "c"]);
  });
});

describe("removing an account while loadFolders is in flight", () => {
  const account = (id: string) => ({ id, email: `${id}@x.test`, displayName: id }) as Account;

  beforeEach(() => {
    resetStore(mail);
    vi.restoreAllMocks();
    vi.spyOn(api, "removeAccount").mockResolvedValue(null);
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
  });

  it("does not write folders, foldersLoading, or foldersError back when loadFolders resolves or rejects after removeAccount", async () => {
    // Resolve case
    mail.accounts.items = [account("a")];
    let resolveFolders!: (v: Folder[]) => void;
    vi.spyOn(api, "listFolders").mockReturnValueOnce(new Promise((r) => (resolveFolders = r)));
    const loading = mail.loadFolders("a");
    await mail.removeAccount("a");
    resolveFolders(folders);
    expect(await loading).toEqual([]);
    expect("a" in mail.accounts.folders).toBe(false);
    expect("a" in mail.accounts.foldersLoading).toBe(false);
    expect("a" in mail.accounts.foldersError).toBe(false);

    // Reject case
    mail.accounts.items = [account("b")];
    let rejectFolders!: (err: Error) => void;
    vi.spyOn(api, "listFolders").mockReturnValueOnce(new Promise((_, rej) => (rejectFolders = rej)));
    const failing = mail.loadFolders("b");
    await mail.removeAccount("b");
    rejectFolders(new Error("connection dropped"));
    expect(await failing).toEqual([]);
    expect("b" in mail.accounts.folders).toBe(false);
    expect("b" in mail.accounts.foldersLoading).toBe(false);
    expect("b" in mail.accounts.foldersError).toBe(false);
  });
});
