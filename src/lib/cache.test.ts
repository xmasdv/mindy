import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { mockInvoke } from "./mock";
import { refOf, type Account, type CachedPage, type Folder, type MessagePage, type ServerRow, type UnifiedPage } from "./types";
import { cachedRow, live, select, detailOf, keysOf, ref, resetStore, typedError, uidOfRow } from "./test-support";
import { expandAndOpenInbox, folderStatusReceived, init, loadFolders, mailChanged } from "./mail/accounts";
import { replaceRows } from "./mail/list";
import { rowAccountId, rowFolderName } from "./mail/rows";
import type { ListRow } from "./types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const OFFLINE = "Could not reach the server. Check your connection.";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const row = (uid: number, over: Partial<ServerRow> = {}): ServerRow => ({
  uid,
  subject: `s${uid}`,
  from: [],
  to: [],
  date: `2025-07-0${uid}T10:00:00Z`,
  seen: true,
  flagged: false,
  answered: false,
  hasAttachments: false,
  size: 1,
  senderVerified: false,
  ...over,
});

/** What `cached_messages` returns: only the persisted fields, with the UIDVALIDITY. */
const cachedPage = (rows: ServerRow[], uidValidity = 1): CachedPage => ({
  uidValidity,
  messages: rows.map(({ to: _to, size: _size, hasAttachments: _has, ...r }) => r),
});

const serverPage = (messages: ServerRow[], total = messages.length): MessagePage => ({
  folder: "INBOX",
  total,
  page: 0,
  pageSize: 50,
  uidValidity: null,
  messages,
});

const account = (id: string): Account => ({
  id,
  displayName: id,
  email: `${id}@example.com`,
  username: id,
  imap: { host: "imap.example.com", port: 993, security: "tls" },
  smtp: { host: "smtp.example.com", port: 465, security: "tls" },
  auth: "password",
});

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("cached folder open", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.list.unified = false;
    mail.list.unifiedView = "all";
  });

  it("shows cached headers at once with a syncing state, then the server result", async () => {
    const server = deferred<MessagePage>();
    vi.spyOn(api, "cachedMessages").mockResolvedValue(cachedPage([row(1, { subject: "cached" })]));
    vi.spyOn(api, "listMessages").mockReturnValue(server.promise);

    const opening = mail.selectFolder("a", "INBOX");
    await vi.waitFor(() => expect(mail.list.messages.map((m) => m.subject)).toEqual(["cached"]));
    expect(mail.list.syncing).toBe(true);
    expect(mail.list.listError).toBeNull();

    server.resolve(serverPage([row(2, { subject: "fresh" }), row(1, { subject: "cached" })]));
    await opening;
    expect(mail.list.messages.map((m) => m.subject)).toEqual(["fresh", "cached"]);
    expect(mail.list.total).toBe(2);
    expect(mail.list.syncing).toBe(false);
  });

  it("drops a cached answer that arrives after the server's", async () => {
    const cached = deferred<CachedPage | null>();
    vi.spyOn(api, "cachedMessages").mockReturnValue(cached.promise);
    vi.spyOn(api, "listMessages").mockResolvedValue(serverPage([row(2, { subject: "fresh" })]));

    await mail.selectFolder("a", "INBOX");
    cached.resolve(cachedPage([row(1, { subject: "stale" })]));
    await flush();
    expect(mail.list.messages.map((m) => m.subject)).toEqual(["fresh"]);
  });

  it("keeps the cached list and reports the failure when the server cannot be reached", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(cachedPage([row(1, { subject: "cached" })]));
    const server = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockReturnValue(server.promise);
    const opening = mail.selectFolder("a", "INBOX");
    await vi.waitFor(() => expect(mail.list.messages).toHaveLength(1));
    server.reject(typedError("network", "offline"));
    await opening;
    expect(mail.list.messages.map((m) => m.subject)).toEqual(["cached"]);
    expect(mail.list.listError).toBeNull();
    expect(mail.list.syncError).toBe(OFFLINE);
    expect(mail.list.syncing).toBe(false);
  });

  it("still shows the cache, with the error, when the server fails before the cache arrives", async () => {
    const cached = deferred<CachedPage | null>();
    vi.spyOn(api, "cachedMessages").mockReturnValue(cached.promise);
    vi.spyOn(api, "listMessages").mockRejectedValue(typedError("network", "offline"));
    await mail.selectFolder("a", "INBOX");
    expect(mail.list.listError).toBe(OFFLINE);
    expect(mail.list.messages).toHaveLength(0);

    cached.resolve(cachedPage([row(1, { subject: "cached" })]));
    await vi.waitFor(() => expect(mail.list.messages.map((m) => m.subject)).toEqual(["cached"]));
    expect(mail.list.listError).toBeNull();
    expect(mail.list.syncError).toBe(OFFLINE);
    expect(mail.list.messages[0].state).toBe("display");
  });

  it("shows the error state when nothing was cached and the server fails", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "listMessages").mockRejectedValue(typedError("network", "offline"));
    await mail.selectFolder("a", "INBOX");
    expect(mail.list.messages).toHaveLength(0);
    expect(mail.list.listError).toBe(OFFLINE);
  });

  it("does not read the cache again when refreshing a list already on screen", async () => {
    const cached = vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "listMessages").mockResolvedValue(serverPage([row(1)]));
    await mail.selectFolder("a", "INBOX");
    expect(cached).toHaveBeenCalledTimes(1);
    await mail.refresh();
    expect(cached).toHaveBeenCalledTimes(1);
  });

  it("a cache that cannot be read is ignored", async () => {
    vi.spyOn(api, "cachedMessages").mockRejectedValue(new Error("locked"));
    vi.spyOn(api, "listMessages").mockResolvedValue(serverPage([row(1)]));
    await mail.selectFolder("a", "INBOX");
    expect(mail.list.messages).toHaveLength(1);
    expect(mail.list.listError).toBeNull();
  });
});

describe("cached unified inbox", () => {
  const unifiedPage = (messages: UnifiedPage["messages"]): UnifiedPage => ({ messages, cursor: null, failures: [], total: messages.length });

  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.accounts.items = [account("a"), account("b")];
  });

  it("merges the cached inboxes newest first, then shows the server result", async () => {
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) =>
      id === "a" ? cachedPage([row(1, { subject: "a-old" })]) : cachedPage([row(3, { subject: "b-new" })]),
    );
    const serverA = deferred<MessagePage>();
    const serverB = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockImplementation((id) => (id === "a" ? serverA.promise : serverB.promise));

    const opening = mail.selectUnified("all");
    await vi.waitFor(() => expect(mail.list.messages).toHaveLength(2));
    expect(mail.list.messages.map((m) => [rowAccountId(m), m.subject])).toEqual([
      ["b", "b-new"],
      ["a", "a-old"],
    ]);
    expect(mail.list.messages.every((m) => rowFolderName(m) === "INBOX")).toBe(true);
    expect(new Set(mail.list.messages.map((m) => m.id)).size).toBe(2);
    expect(mail.list.syncing).toBe(true);

    serverA.resolve(serverPage([row(4, { subject: "server" })]));
    serverB.resolve(serverPage([]));
    await opening;
    expect(mail.list.messages.map((m) => m.subject)).toEqual(["server"]);
    expect(mail.list.syncing).toBe(false);
  });

  it("filters the cached inboxes for the unread and flagged views", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(
      cachedPage([row(1, { seen: false, subject: "unread" }), row(2, { seen: true, flagged: true, subject: "flagged" })]),
    );
    const server = deferred<UnifiedPage>();
    vi.spyOn(api, "searchUnified").mockReturnValue(server.promise);

    const opening = mail.selectUnified("unseen");
    await vi.waitFor(() => expect(mail.list.messages.length).toBeGreaterThan(0));
    expect(new Set(mail.list.messages.map((m) => m.subject))).toEqual(new Set(["unread"]));
    server.resolve(unifiedPage([]));
    await opening;
  });
});

describe("cached rows are display-only until the server list replaces them", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.list.unified = false;
    mail.accounts.folders = { a: [] };
  });

  async function showCachedOnly() {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(cachedPage([row(1, { seen: false }), row(2)]));
    const list = vi.spyOn(api, "listMessages").mockRejectedValue(typedError("network", "offline"));
    await mail.selectFolder("a", "INBOX");
    await vi.waitFor(() => expect(mail.list.messages).toHaveLength(2));
    return { list };
  }

  it("syncs first for flag and move on cached rows (and does nothing while offline)", async () => {
    const setFlag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    const { list } = await showCachedOnly();
    const error = vi.spyOn(toasts, "error").mockImplementation(() => 0);
    expect(mail.list.displayOnly).toBe(true);
    expect(mail.list.messages.every((m) => m.state === "display" && m.to.length === 0 && m.size === 0)).toBe(true);

    const [k1] = keysOf(mail.list.messages);
    await mail.setSeen([k1], true);
    await mail.toggleFlagged([k1]);
    await mail.toggleRead([k1]);
    select(mail, [k1]);
    await mail.setSeen([...mail.selection.selected], true);
    await mail.setFlagged([k1], true);
    await mail.moveSelected("a", "Archive", [k1]);
    // Every flag/move action tried to sync the list first, and told the user it could not (offline): nothing was sent.
    expect(list.mock.calls.length).toBeGreaterThan(1);
    expect(error).toHaveBeenCalledWith("The folder could not be synced, so nothing was changed. Try again when you are online.");
    expect(setFlag).not.toHaveBeenCalled();
    expect(move).not.toHaveBeenCalled();
    expect(mail.list.messages).toHaveLength(2);
    expect(mail.list.hasMore).toBe(false);

    // Back online: the same action syncs the list (the index rows become live rows of the same ids) and then runs.
    list.mockResolvedValue({ ...serverPage([row(2), row(1)]), uidValidity: 1 });
    await mail.setSeen([k1], false);
    expect(mail.list.displayOnly).toBe(false);
    expect(setFlag).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 2)], "seen", false); // k1 is the newest row (uid 2)
  });

  it("opens cached index rows with uidValidity immediately, while refusing unbound rows without uidValidity", async () => {
    const getMessage = vi.spyOn(api, "getMessage").mockImplementation(async (r) => detailOf(r));
    await showCachedOnly();
    const [k1] = keysOf(mail.list.messages);

    await mail.open(k1);
    expect(mail.reader.openKey).toBe(k1);
    expect(getMessage).toHaveBeenCalledExactlyOnceWith(ref("a", "INBOX", 2, 1), false);

    // Unbound rows (uidValidity: null) cannot be opened.
    getMessage.mockClear();
    mail.reader.close();
    replaceRows(mail, [{ ...row(9), state: "display", source: "unbound", id: "unbound-9", accountId: "a", folder: "INBOX", uidValidity: null, to: [], size: 0 }]);
    await mail.open("unbound-9");
    expect(mail.reader.openKey).toBeNull();
    expect(getMessage).not.toHaveBeenCalled();
  });

  it("deletes cached index rows with uidValidity immediately without loadList, rolling back and reloading on stale_folder", async () => {
    const loadList = vi.spyOn(mail, "loadList").mockResolvedValue();
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(null);
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
    vi.spyOn(toasts, "success").mockImplementation(() => 0);

    mail.accounts.folders = { a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    mail.list.messages = [cachedRow("a", "INBOX", 1, 5), cachedRow("a", "INBOX", 2, 5)];
    mail.list.total = 2;
    const [k1, k2] = keysOf(mail.list.messages);

    await mail.deleteRows([k1]);
    expect(loadList).not.toHaveBeenCalled();
    expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 5)], false);
    expect(keysOf(mail.list.messages)).toEqual([k2]);

    del.mockRejectedValueOnce(typedError("stale_folder", "stale"));
    await mail.deleteRows([k2]);
    expect(del).toHaveBeenCalledTimes(2);
    expect(keysOf(mail.list.messages)).toEqual([k2]);
    expect(loadList).toHaveBeenCalledOnce();
  });

  it("sends the row's ref (with the list's UIDVALIDITY) with the open so the server can refuse a stale one", async () => {
    const getMessage = vi.spyOn(api, "getMessage").mockImplementation(async (r) => detailOf(r));
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "listMessages").mockResolvedValue({ ...serverPage([row(1, { seen: true })]), uidValidity: 5 });
    await mail.selectFolder("a", "INBOX");
    await mail.open(mail.list.messages[0].id);
    expect(getMessage).toHaveBeenCalledWith(ref("a", "INBOX", 1, 5), false);
  });

  it("keeps cached rows of accounts that failed in the unified list, display-only", async () => {
    mail.accounts.items = [account("a"), account("b")];
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) =>
      id === "b" ? cachedPage([row(3, { subject: "b-cached" })]) : null,
    );
    vi.spyOn(api, "listMessages").mockImplementation(async (id) => {
      if (id === "a") return { ...serverPage([row(4, { subject: "a-live" })]), uidValidity: 1 };
      throw typedError("timeout", "timeout");
    });
    await mail.selectUnified("all");
    expect(mail.list.messages.map((m) => [rowAccountId(m), m.subject, !!(m.state === "display")])).toEqual([
      ["a", "a-live", false],
      ["b", "b-cached", true],
    ]);
    expect(mail.list.unifiedFailures).toHaveLength(1);
  });
});

const detailRow = (uid: number): ListRow => live("a", "INBOX", uid, 1, row(uid));

describe("cached rows never lend their selection, reader or recovery state to live ones", () => {

  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.list.unified = false;
    mail.accounts.folders = { a: [], b: [] };
    mail.composer.reset();
  });

  it("does not transfer a cached selection across UIDVALIDITY", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(cachedPage([row(1), row(2)], 1));
    const server = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockReturnValue(server.promise);
    const opening = mail.selectFolder("a", "INBOX");
    await vi.waitFor(() => expect(mail.list.messages).toHaveLength(2));
    const keys = keysOf(mail.list.messages);
    select(mail, [...keys]);
    mail.selection.selectionAnchor = keys[0];
    mail.selection.cursorKey = keys[1];
    mail.beginPointerMove(keys[0], 7, 0, 0);

    // The folder was recreated: the same UIDs are other messages now.
    server.resolve({ ...serverPage([row(2, { subject: "other" }), row(1, { subject: "other too" })]), uidValidity: 2 });
    await opening;
    expect(mail.list.displayOnly).toBe(false);
    expect([...mail.selection.selected]).toEqual([]);
    expect(mail.selection.selectionAnchor).toBeNull();
    expect(mail.selection.cursorKey).toBeNull();
    expect(mail.ui.dragRows).toEqual([]);

    // Nothing selected, so a batch action reaches no message.
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(null);
    await mail.deleteRows([...mail.selection.selected]);
    expect(del).not.toHaveBeenCalled();
  });

  it("clears the selection of live rows too when the folder generation changes", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    const list = vi.spyOn(api, "listMessages").mockResolvedValue({ ...serverPage([row(2), row(1)]), uidValidity: 1 });
    await mail.selectFolder("a", "INBOX");
    select(mail, [mail.list.messages[0].id]);
    list.mockResolvedValue({ ...serverPage([row(2), row(1)]), uidValidity: 9 });
    await mail.refresh();
    expect([...mail.selection.selected]).toEqual([]);
  });

  it("keeps the reader open when a failed refresh falls back to a cached row of the same generation", async () => {
    mail.accounts.items = [account("a"), account("b")];
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) => (id === "b" ? cachedPage([row(3)]) : null));
    let bFails = false;
    vi.spyOn(api, "listMessages").mockImplementation(async (id) => {
      if (id === "a") return { ...serverPage([row(4)]), uidValidity: 1 };
      if (bFails) throw typedError("timeout", "timeout");
      return { ...serverPage([row(3)]), uidValidity: 1 };
    });
    vi.spyOn(api, "getMessage").mockImplementation(async (r) => detailOf(r));
    await mail.selectUnified("all");
    const bRow = mail.list.messages.find((m) => rowAccountId(m) === "b")!;
    await mail.open(bRow.id);
    expect(mail.reader.openKey).toBe(bRow.id);

    // Account b fails on refresh: its row is cached with the same uidValidity, so the open reader stays open.
    bFails = true;
    await mail.refresh();
    expect(mail.list.messages.find((m) => rowAccountId(m) === "b")?.state).toBe("display");
    expect(mail.reader.openKey).toBe(bRow.id);
    expect(mail.reader.detail).not.toBeNull();
  });

  it("an unbound row (without uidValidity) closes the reader, so reply, forward and images have nothing to act on", async () => {
    const getMessage = vi.spyOn(api, "getMessage").mockImplementation(async (r) => detailOf(r));
    const trust = vi.spyOn(api, "trustSender").mockResolvedValue(null);
    mail.list.current = { accountId: "a", folder: "INBOX" };
    replaceRows(mail, [{ ...detailRow(3) }]);
    await mail.open(mail.list.messages[0].id);
    expect(mail.reader.detail && refOf(mail.reader.detail)).toEqual(ref("a", "INBOX", 3));
    getMessage.mockClear();

    // The same message comes back as an unbound row (no uidValidity): reader must close.
    replaceRows(mail, [{ ...row(3), state: "display", source: "unbound", id: "unbound-3", accountId: "a", folder: "INBOX", uidValidity: null, to: [], size: 0 }]);
    expect(mail.reader.openKey).toBeNull();
    expect(mail.reader.detail).toBeNull();
    for (const mode of ["reply", "replyAll", "forward"] as const) mail.startCompose(mode);
    expect(mail.composer.draft).toBeNull();
    await mail.showRemoteImages();
    await mail.trustSender("ana@example.com");
    expect(getMessage).not.toHaveBeenCalled();
    expect(trust).not.toHaveBeenCalled();
  });

  it("replaces a failed account's cached row when it recovers on load more", async () => {
    mail.accounts.items = [account("a"), account("b")];
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) => (id === "b" ? cachedPage([row(3, { subject: "b-cached" })]) : null));
    let bRecovers = false;
    vi.spyOn(api, "listMessages").mockImplementation(async (id, _folder, page) => {
      if (id === "a") return { ...serverPage([row(page === 0 ? 4 : 2)]), total: 2, uidValidity: 1 };
      if (!bRecovers) throw typedError("timeout", "timeout");
      return { ...serverPage([row(3)]), total: 2, uidValidity: 1 };
    });
    await mail.selectUnified("all");
    const before = mail.list.messages.find((m) => rowAccountId(m) === "b")!;
    expect(before.state).toBe("display");
    const rowId = before.id;
    select(mail, [rowId]);

    // On load more the account answers: the same UID comes back live.
    bRecovers = true;
    await mail.loadMore();
    const after = mail.list.messages.filter((m) => rowAccountId(m) === "b");
    expect(after).toHaveLength(1);
    expect(after[0].state).toBe("live");
    expect(after[0].id).toBe(rowId);
    expect(mail.list.messages.map((m) => uidOfRow(m)).sort()).toEqual([2, 3, 4]);
    expect(mail.list.unifiedFailures).toEqual([]);
    expect(mail.list.hasMore).toBe(true);
    // Same generation, same UID: it is the very message the user selected.
    expect([...mail.selection.selected]).toEqual([rowId]);
  });
});

describe("removing an account whose local index could not be deleted", () => {
  it("drops the account and reports the leftover file", async () => {
    mail.accounts.items = [account("a"), account("b")];
    vi.spyOn(api, "removeAccount").mockRejectedValue(new Error("The account was removed, but the local header index could not be deleted"));
    vi.spyOn(api, "listAccounts").mockResolvedValue([account("b")]);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    vi.spyOn(api, "listFolders").mockResolvedValue([]);
    await mail.removeAccount("a");
    expect(mail.accounts.items.map((a) => a.id)).toEqual(["b"]);
  });

  it("keeps the account when it is really still there", async () => {
    mail.accounts.items = [account("a")];
    vi.spyOn(api, "removeAccount").mockRejectedValue(new Error("Credential store error: locked"));
    vi.spyOn(api, "listAccounts").mockResolvedValue([account("a")]);
    await mail.removeAccount("a");
    expect(mail.accounts.items.map((a) => a.id)).toEqual(["a"]);
  });
});

describe("browser preview header index", () => {
  it("serves cached headers and keeps the on/off choice", async () => {
    const page = (await mockInvoke("cached_messages", { accountId: "a1", folder: "INBOX" })) as CachedPage;
    expect(typeof page.uidValidity).toBe("number");
    expect(page.messages.length).toBeGreaterThan(0);
    // Like the real index: no recipients and no size.
    expect(page.messages.every((m) => !("to" in m) && !("size" in m))).toBe(true);
    expect(await mockInvoke("get_header_cache_enabled", {})).toBe(true);
    await mockInvoke("set_header_cache_enabled", { enabled: false });
    expect(await mockInvoke("get_header_cache_enabled", {})).toBe(false);
    await mockInvoke("set_header_cache_enabled", { enabled: true });
    expect(await mockInvoke("clear_header_cache", {})).toBeNull();
  });
});

describe("startup cache and navigation races", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    mail.accounts.status = {};
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.accounts.items = [account("a"), account("b")];
  });

  it("mailChanged does not cancel an in-flight initial cached load while the list is still empty", async () => {
    vi.useFakeTimers();
    try {
      const cached = deferred<CachedPage | null>();
      const serverA = deferred<MessagePage>();
      const serverB = deferred<MessagePage>();
      vi.spyOn(api, "cachedMessages").mockImplementation((id) =>
        id === "a" ? cached.promise : Promise.resolve(null),
      );
      const list = vi.spyOn(api, "listMessages").mockImplementation((id) => (id === "a" ? serverA.promise : serverB.promise));

      const opening = mail.selectUnified("all");
      expect(mail.list.listLoading).toBe(true);
      expect(mail.list.messages).toHaveLength(0);

      mailChanged(mail, "a", "INBOX");
      await vi.advanceTimersByTimeAsync(350);

      expect(list).toHaveBeenCalledTimes(2);

      cached.resolve(cachedPage([row(1, { subject: "cached-row" })]));
      await vi.advanceTimersByTimeAsync(0);
      expect(mail.list.messages.map((m) => m.subject)).toEqual(["cached-row"]);

      serverA.resolve(serverPage([row(2, { subject: "live-row" })]));
      serverB.resolve(serverPage([]));
      await opening;
      expect(mail.list.messages.map((m) => m.subject)).toEqual(["live-row"]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("expandAndOpenInbox does not overwrite a navigation made while folders were loading", async () => {
    const folders = deferred<Folder[]>();
    vi.spyOn(api, "listFolders").mockReturnValue(folders.promise);
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "listMessages").mockResolvedValue(serverPage([]));
    const selectFolderSpy = vi.spyOn(mail, "selectFolder");

    const expanding = expandAndOpenInbox(mail, "a");
    await mail.selectUnified("all");

    folders.resolve([{ path: "Inbox", name: "Inbox", delimiter: "/", role: "inbox", selectable: true }]);
    await expanding;

    expect(mail.list.unified).toBe(true);
    expect(mail.list.current).toBeNull();
    // Immediate INBOX load started once; resolving folders after navigation did not switch to "Inbox".
    expect(selectFolderSpy).toHaveBeenCalledTimes(1);
    expect(selectFolderSpy).toHaveBeenCalledWith("a", "INBOX");
  });

  it("expandAndOpenInbox renders cached INBOX rows immediately while listFolders is pending or fails", async () => {
    const folders = deferred<Folder[]>();
    const liveList = deferred<MessagePage>();
    vi.spyOn(api, "listFolders").mockReturnValue(folders.promise);
    vi.spyOn(api, "cachedMessages").mockResolvedValue(cachedPage([row(1, { subject: "cached-boot" })]));
    vi.spyOn(api, "listMessages").mockReturnValue(liveList.promise);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);

    const expanding = expandAndOpenInbox(mail, "a");
    // Flush microtasks for cachedMessages without resolving listFolders or listMessages.
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();

    expect(mail.accounts.expanded["a"]).toBe(true);
    expect(mail.list.messages.map((m) => m.subject)).toEqual(["cached-boot"]);

    folders.reject(new Error("offline"));
    liveList.reject(new Error("offline"));
    await expanding;

    expect(mail.list.messages.map((m) => m.subject)).toEqual(["cached-boot"]);
    expect(api.folderStatus).not.toHaveBeenCalled();
  });

  it("init does not call folderStatus for inactive accounts and caps visible status below 60 folders", async () => {
    vi.spyOn(api, "listAccounts").mockResolvedValue([account("a"), account("b"), account("c")]);
    vi.spyOn(api, "listSignatures").mockResolvedValue({ items: [], defaults: {} } as never);
    vi.spyOn(api, "getNotificationsEnabled").mockResolvedValue(false);
    vi.spyOn(api, "getNotificationSound").mockResolvedValue(false);
    const manyFolders: Folder[] = Array.from({ length: 65 }, (_, i) => ({
      path: i === 0 ? "INBOX" : `Folder${i}`,
      name: i === 0 ? "INBOX" : `Folder${i}`,
      delimiter: "/",
      role: i === 0 ? "inbox" : null,
      selectable: true,
    }));
    vi.spyOn(api, "listFolders").mockResolvedValue(manyFolders);
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "listMessages").mockResolvedValue(serverPage([row(1)]));
    const folderStatus = vi.spyOn(api, "folderStatus").mockResolvedValue([{ path: "INBOX", unseen: 2, total: 5 }]);

    await init(mail);

    // No calls for inactive accounts "b" or "c", and active account is capped well below 60 folders.
    expect(folderStatus).toHaveBeenCalledTimes(1);
    for (const [id, paths] of folderStatus.mock.calls) {
      expect(id).toBe("a");
      expect(paths![0]).toBe("INBOX");
      expect(paths!.length).toBeLessThanOrEqual(12);
    }

    folderStatus.mockClear();
    await loadFolders(mail, "b");
    expect(folderStatus).not.toHaveBeenCalled();
  });

  it("expandAndOpenInbox queries visible top-level non-INBOX statuses lazily after INBOX loads, skipping nested children", async () => {
    const order: string[] = [];
    const folders: Folder[] = [
      { path: "Inbox", name: "Inbox", delimiter: "/", role: "inbox", selectable: true },
      { path: "Spam", name: "Spam", delimiter: "/", role: "junk", selectable: true },
      { path: "Projects", name: "Projects", delimiter: "/", role: null, selectable: false },
      { path: "Projects/Alpha", name: "Alpha", delimiter: "/", role: null, selectable: true },
    ];
    vi.spyOn(api, "listFolders").mockResolvedValue(folders);
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    const listMessages = vi.spyOn(api, "listMessages").mockImplementation(async (_id, folder) => {
      order.push(`listMessages:${folder}`);
      return serverPage([row(1)]);
    });
    const folderStatus = vi.spyOn(api, "folderStatus").mockImplementation(async (_id, paths) => {
      order.push(`folderStatus:${paths.join(",")}`);
      return paths.map((path) => ({ path, unseen: 1, total: 2 }));
    });

    await expandAndOpenInbox(mail, "a");
    await Promise.resolve();

    // Case-variant "Inbox" does not trigger a second listMessages call.
    expect(listMessages).toHaveBeenCalledTimes(1);
    expect(order[0]).toBe("listMessages:INBOX");
    const queried = new Set(folderStatus.mock.calls.flatMap(([, paths]) => paths ?? []));
    expect(queried.has("INBOX")).toBe(true);
    expect(queried.has("Spam")).toBe(true);
    expect(queried.has("Projects/Alpha")).toBe(false);
  });

  it("selectFolder on a non-INBOX folder refreshes its status lazily after listMessages", async () => {
    const order: string[] = [];
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "listMessages").mockImplementation(async () => {
      order.push("listMessages");
      return serverPage([row(1)]);
    });
    const folderStatus = vi.spyOn(api, "folderStatus").mockImplementation(async (_id, paths) => {
      order.push(`folderStatus:${paths.join(",")}`);
      return [{ path: "Sent", unseen: 1, total: 3 }];
    });

    await mail.selectFolder("a", "Sent");
    await Promise.resolve();

    expect(order).toEqual(["listMessages", "folderStatus:Sent"]);
    expect(folderStatus).toHaveBeenCalledWith("a", ["Sent"]);
  });

  it("folderStatusReceived updates account status and syncs taskbar badge", () => {
    vi.useFakeTimers();
    try {
      const badge = vi.spyOn(api, "setTaskbarBadge").mockResolvedValue(null);
      mail.accounts.items = [account("a"), account("b")];
      mail.accounts.status = {};
      folderStatusReceived(mail, { accountId: "b", status: { path: "INBOX", unseen: 4, total: 10 } });

      expect(mail.accounts.unseenOf("b", "INBOX")).toBe(4);
      vi.advanceTimersByTime(300);
      expect(badge).toHaveBeenLastCalledWith(4);
    } finally {
      vi.useRealTimers();
    }
  });
});
