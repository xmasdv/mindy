import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { mockInvoke } from "./mock";
import { refKey, refOf, type Account, type CachedPage, type MessagePage, type MessageSummary, type UnifiedPage } from "./types";
import { detailOf, keysOf, ref, resetStore, typedError } from "./test-support";
import { replaceRows } from "./mail/list";
import { ingest } from "./mail/rows";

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

const row = (uid: number, over: Partial<MessageSummary> = {}): MessageSummary => ({
  uid,
  subject: `s${uid}`,
  from: [],
  to: [],
  date: `2025-07-0${uid}T10:00:00Z`,
  seen: true,
  flagged: false,
  answered: false,
  size: 1,
  ...over,
});

/** What `cached_messages` returns: only the persisted fields, with the UIDVALIDITY. */
const cachedPage = (rows: MessageSummary[], uidValidity = 1): CachedPage => ({
  uidValidity,
  messages: rows.map(({ to: _to, size: _size, ...r }) => r),
});

const serverPage = (messages: MessageSummary[], total = messages.length): MessagePage => ({
  folder: "INBOX",
  total,
  page: 0,
  pageSize: 50,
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
    mail.unified = false;
    mail.unifiedView = "all";
  });

  it("shows cached headers at once with a syncing state, then the server result", async () => {
    const server = deferred<MessagePage>();
    vi.spyOn(api, "cachedMessages").mockResolvedValue(cachedPage([row(1, { subject: "cached" })]));
    vi.spyOn(api, "listMessages").mockReturnValue(server.promise);

    const opening = mail.selectFolder("a", "INBOX");
    await vi.waitFor(() => expect(mail.messages.map((m) => m.subject)).toEqual(["cached"]));
    expect(mail.syncing).toBe(true);
    expect(mail.listError).toBeNull();

    server.resolve(serverPage([row(2, { subject: "fresh" }), row(1, { subject: "cached" })]));
    await opening;
    expect(mail.messages.map((m) => m.subject)).toEqual(["fresh", "cached"]);
    expect(mail.total).toBe(2);
    expect(mail.syncing).toBe(false);
  });

  it("drops a cached answer that arrives after the server's", async () => {
    const cached = deferred<CachedPage | null>();
    vi.spyOn(api, "cachedMessages").mockReturnValue(cached.promise);
    vi.spyOn(api, "listMessages").mockResolvedValue(serverPage([row(2, { subject: "fresh" })]));

    await mail.selectFolder("a", "INBOX");
    cached.resolve(cachedPage([row(1, { subject: "stale" })]));
    await flush();
    expect(mail.messages.map((m) => m.subject)).toEqual(["fresh"]);
  });

  it("keeps the cached list and reports the failure when the server cannot be reached", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(cachedPage([row(1, { subject: "cached" })]));
    const server = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockReturnValue(server.promise);
    const opening = mail.selectFolder("a", "INBOX");
    await vi.waitFor(() => expect(mail.messages).toHaveLength(1));
    server.reject(typedError("network", "offline"));
    await opening;
    expect(mail.messages.map((m) => m.subject)).toEqual(["cached"]);
    expect(mail.listError).toBeNull();
    expect(mail.syncError).toBe(OFFLINE);
    expect(mail.syncing).toBe(false);
  });

  it("still shows the cache, with the error, when the server fails before the cache arrives", async () => {
    const cached = deferred<CachedPage | null>();
    vi.spyOn(api, "cachedMessages").mockReturnValue(cached.promise);
    vi.spyOn(api, "listMessages").mockRejectedValue(typedError("network", "offline"));
    await mail.selectFolder("a", "INBOX");
    expect(mail.listError).toBe(OFFLINE);
    expect(mail.messages).toHaveLength(0);

    cached.resolve(cachedPage([row(1, { subject: "cached" })]));
    await vi.waitFor(() => expect(mail.messages.map((m) => m.subject)).toEqual(["cached"]));
    expect(mail.listError).toBeNull();
    expect(mail.syncError).toBe(OFFLINE);
    expect(mail.messages[0].cached).toBe(true);
  });

  it("shows the error state when nothing was cached and the server fails", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "listMessages").mockRejectedValue(typedError("network", "offline"));
    await mail.selectFolder("a", "INBOX");
    expect(mail.messages).toHaveLength(0);
    expect(mail.listError).toBe(OFFLINE);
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
    expect(mail.messages).toHaveLength(1);
    expect(mail.listError).toBeNull();
  });
});

describe("cached unified inbox", () => {
  const unifiedPage = (messages: UnifiedPage["messages"]): UnifiedPage => ({ messages, cursor: null, failures: [], total: messages.length });

  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.accounts = [account("a"), account("b")];
  });

  it("merges the cached inboxes newest first, then shows the server result", async () => {
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) =>
      id === "a" ? cachedPage([row(1, { subject: "a-old" })]) : cachedPage([row(3, { subject: "b-new" })]),
    );
    const server = deferred<UnifiedPage>();
    vi.spyOn(api, "listUnifiedInbox").mockReturnValue(server.promise);

    const opening = mail.selectUnified("all");
    await vi.waitFor(() => expect(mail.messages).toHaveLength(2));
    expect(mail.messages.map((m) => [m.accountId, m.subject])).toEqual([
      ["b", "b-new"],
      ["a", "a-old"],
    ]);
    expect(mail.messages.every((m) => m.folder === "INBOX")).toBe(true);
    expect(new Set(mail.messages.map((m) => mail.rowId(m))).size).toBe(2);
    expect(mail.syncing).toBe(true);

    server.resolve(unifiedPage([{ ...row(4, { subject: "server" }), accountId: "a", folder: "INBOX" }]));
    await opening;
    expect(mail.messages.map((m) => m.subject)).toEqual(["server"]);
    expect(mail.syncing).toBe(false);
  });

  it("filters the cached inboxes for the unread and flagged views", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(
      cachedPage([row(1, { seen: false, subject: "unread" }), row(2, { seen: true, flagged: true, subject: "flagged" })]),
    );
    const server = deferred<UnifiedPage>();
    vi.spyOn(api, "searchUnified").mockReturnValue(server.promise);

    const opening = mail.selectUnified("unseen");
    await vi.waitFor(() => expect(mail.messages.length).toBeGreaterThan(0));
    expect(new Set(mail.messages.map((m) => m.subject))).toEqual(new Set(["unread"]));
    server.resolve(unifiedPage([]));
    await opening;
  });
});

describe("cached rows are display-only until the server list replaces them", () => {
  const detail = detailOf(ref("a", "INBOX", 1));

  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.unified = false;
    mail.folders = { a: [] };
  });

  async function showCachedOnly() {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(cachedPage([row(1, { seen: false }), row(2)]));
    const server = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockReturnValue(server.promise);
    const opening = mail.selectFolder("a", "INBOX");
    await vi.waitFor(() => expect(mail.messages).toHaveLength(2));
    return { server, opening };
  }

  it("refuses open, flag, move and delete on cached rows", async () => {
    const getMessage = vi.spyOn(api, "getMessage").mockResolvedValue(detail);
    const setFlag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(null);
    const { server, opening } = await showCachedOnly();
    expect(mail.displayOnly).toBe(true);
    expect(mail.messages.every((m) => m.cached && m.to.length === 0 && m.size === 0)).toBe(true);

    const [k1, k2] = keysOf(mail.messages);
    await mail.open(k1);
    await mail.setSeen([k1], true);
    await mail.toggleFlagged([k1]);
    await mail.toggleRead(k1);
    await mail.deleteRows([k1]);
    mail.selectedRows = [k1, k2];
    await mail.setSeen(mail.selectedRows, true);
    await mail.setFlagged([k1], true);
    await mail.deleteRows([k1, k2]);
    await mail.moveSelected("a", "Archive", [k1]);
    expect(mail.openKey).toBeNull();
    expect(getMessage).not.toHaveBeenCalled();
    expect(setFlag).not.toHaveBeenCalled();
    expect(move).not.toHaveBeenCalled();
    expect(del).not.toHaveBeenCalled();
    expect(mail.messages).toHaveLength(2);
    expect(mail.hasMore).toBe(false);

    server.resolve({ ...serverPage([row(2), row(1)]), uidValidity: 1 });
    await opening;
    await vi.waitFor(() => expect(mail.displayOnly).toBe(false)); // the refused actions asked for a refresh
    await mail.setSeen([k1], false);
    expect(setFlag).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 2)], "seen", false); // k1 is the newest row (uid 2)
  });

  it("sends the row's ref (with the list's UIDVALIDITY) with the open so the server can refuse a stale one", async () => {
    const getMessage = vi.spyOn(api, "getMessage").mockImplementation(async (r) => detailOf(r));
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "listMessages").mockResolvedValue({ ...serverPage([row(1, { seen: true })]), uidValidity: 5 });
    await mail.selectFolder("a", "INBOX");
    await mail.open(mail.rowId(mail.messages[0]));
    expect(getMessage).toHaveBeenCalledWith(ref("a", "INBOX", 1, 5), false);
  });

  it("keeps cached rows of accounts that failed in the unified list, display-only", async () => {
    mail.accounts = [account("a"), account("b")];
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) =>
      id === "b" ? cachedPage([row(3, { subject: "b-cached" })]) : null,
    );
    vi.spyOn(api, "listUnifiedInbox").mockResolvedValue({
      messages: [{ ...row(4, { subject: "a-live" }), accountId: "a", folder: "INBOX" }],
      cursor: null,
      failures: [{ accountId: "b", error: "timeout", kind: "timeout" }],
      total: 1,
    });
    await mail.selectUnified("all");
    expect(mail.messages.map((m) => [m.accountId, m.subject, !!m.cached])).toEqual([
      ["a", "a-live", false],
      ["b", "b-cached", true],
    ]);
    expect(mail.unifiedFailures).toHaveLength(1);
  });
});

const detailRow = (uid: number): MessageSummary => ingest([row(uid)], { accountId: "a", folder: "INBOX", uidValidity: 1 })[0];

describe("cached rows never lend their selection, reader or recovery state to live ones", () => {

  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.unified = false;
    mail.folders = { a: [], b: [] };
    mail.compose = null;
  });

  it("does not transfer a cached selection across UIDVALIDITY", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(cachedPage([row(1), row(2)], 1));
    const server = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockReturnValue(server.promise);
    const opening = mail.selectFolder("a", "INBOX");
    await vi.waitFor(() => expect(mail.messages).toHaveLength(2));
    const keys = keysOf(mail.messages);
    mail.selectedRows = [...keys];
    mail.selectionAnchor = keys[0];
    mail.cursorKey = keys[1];
    mail.beginPointerMove(keys[0], 7, 0, 0);

    // The folder was recreated: the same UIDs are other messages now.
    server.resolve({ ...serverPage([row(2, { subject: "other" }), row(1, { subject: "other too" })]), uidValidity: 2 });
    await opening;
    expect(mail.displayOnly).toBe(false);
    expect(mail.selectedRows).toEqual([]);
    expect(mail.selectionAnchor).toBeNull();
    expect(mail.cursorKey).toBeNull();
    expect(mail.dragRows).toEqual([]);

    // Nothing selected, so a batch action reaches no message.
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(null);
    await mail.deleteRows(mail.selectedRows);
    expect(del).not.toHaveBeenCalled();
  });

  it("clears the selection of live rows too when the folder generation changes", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    const list = vi.spyOn(api, "listMessages").mockResolvedValue({ ...serverPage([row(2), row(1)]), uidValidity: 1 });
    await mail.selectFolder("a", "INBOX");
    mail.selectedRows = [mail.rowId(mail.messages[0])];
    list.mockResolvedValue({ ...serverPage([row(2), row(1)]), uidValidity: 9 });
    await mail.refresh();
    expect(mail.selectedRows).toEqual([]);
  });

  it("closes the reader and refuses reader actions when the open row is only cached", async () => {
    mail.accounts = [account("a"), account("b")];
    const live = (uid: number, id: string) => ({ ...row(uid), accountId: id, folder: "INBOX", uidValidity: 1 });
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) => (id === "b" ? cachedPage([row(3)]) : null));
    const list = vi.spyOn(api, "listUnifiedInbox").mockResolvedValue({ messages: [live(4, "a"), live(3, "b")], cursor: null, failures: [], total: 2 });
    vi.spyOn(api, "getMessage").mockImplementation(async (r) => detailOf(r));
    await mail.selectUnified("all");
    const bRow = mail.messages.find((m) => m.accountId === "b")!;
    await mail.open(mail.rowId(bRow));
    expect(mail.openKey).toBe(mail.rowId(bRow));

    // Account b fails on refresh: its row is cached now, so the reader closes.
    list.mockResolvedValue({ messages: [live(4, "a")], cursor: null, failures: [{ accountId: "b", error: "timeout", kind: "timeout" }], total: 1 });
    await mail.refresh();
    expect(mail.messages.find((m) => m.accountId === "b")?.cached).toBe(true);
    expect(mail.openKey).toBeNull();
    expect(mail.detail).toBeNull();
  });

  it("a row that is only cached now closes the reader, so reply, forward and images have nothing to act on", async () => {
    const getMessage = vi.spyOn(api, "getMessage").mockImplementation(async (r) => detailOf(r));
    const trust = vi.spyOn(api, "trustSender").mockResolvedValue(null);
    mail.current = { accountId: "a", folder: "INBOX" };
    replaceRows(mail, [{ ...detailRow(3) }]);
    await mail.open(mail.rowId(mail.messages[0]));
    expect(mail.detail && refOf(mail.detail)).toEqual(ref("a", "INBOX", 3));
    getMessage.mockClear();

    // The same message comes back as a header-index row only: display-only again.
    replaceRows(mail, [{ ...detailRow(3), cached: true }]);
    expect(mail.openKey).toBeNull();
    expect(mail.detail).toBeNull();
    for (const mode of ["reply", "replyAll", "forward"] as const) mail.startCompose(mode);
    expect(mail.compose).toBeNull();
    await mail.showRemoteImages();
    await mail.trustSender("ana@example.com");
    expect(getMessage).not.toHaveBeenCalled();
    expect(trust).not.toHaveBeenCalled();
  });

  it("replaces a failed account's cached row when it recovers on load more", async () => {
    mail.accounts = [account("a"), account("b")];
    const live = (uid: number, id: string) => ({ ...row(uid), accountId: id, folder: "INBOX", uidValidity: 1 });
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) => (id === "b" ? cachedPage([row(3, { subject: "b-cached" })]) : null));
    const list = vi.spyOn(api, "listUnifiedInbox").mockResolvedValue({
      messages: [live(4, "a")],
      cursor: { a: 1, b: 0 },
      failures: [{ accountId: "b", error: "timeout", kind: "timeout" }],
      total: 3,
    });
    await mail.selectUnified("all");
    const before = mail.messages.find((m) => m.accountId === "b")!;
    expect(before.cached).toBe(true);
    const rowId = mail.rowId(before);
    mail.selectedRows = [rowId];

    // On load more the account answers: the same UID comes back live.
    list.mockResolvedValue({ messages: [live(3, "b"), live(2, "a")], cursor: { a: 2, b: 1 }, failures: [], total: 3 });
    await mail.loadMore();
    const after = mail.messages.filter((m) => m.accountId === "b");
    expect(after).toHaveLength(1);
    expect(after[0].cached).toBeFalsy();
    expect(mail.rowId(after[0])).toBe(rowId);
    expect(mail.messages.map((m) => m.uid).sort()).toEqual([2, 3, 4]);
    expect(mail.unifiedFailures).toEqual([]);
    expect(mail.hasMore).toBe(true);
    // Same generation, same UID: it is the very message the user selected.
    expect(mail.selectedRows).toEqual([rowId]);
  });
});

describe("removing an account whose local index could not be deleted", () => {
  it("drops the account and reports the leftover file", async () => {
    mail.accounts = [account("a"), account("b")];
    vi.spyOn(api, "removeAccount").mockRejectedValue(new Error("The account was removed, but the local header index could not be deleted"));
    vi.spyOn(api, "listAccounts").mockResolvedValue([account("b")]);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    vi.spyOn(api, "listFolders").mockResolvedValue([]);
    await mail.removeAccount("a");
    expect(mail.accounts.map((a) => a.id)).toEqual(["b"]);
  });

  it("keeps the account when it is really still there", async () => {
    mail.accounts = [account("a")];
    vi.spyOn(api, "removeAccount").mockRejectedValue(new Error("Credential store error: locked"));
    vi.spyOn(api, "listAccounts").mockResolvedValue([account("a")]);
    await mail.removeAccount("a");
    expect(mail.accounts.map((a) => a.id)).toEqual(["a"]);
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
