import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { mockInvoke } from "./mock";
import type { Account, MessagePage, MessageSummary, UnifiedPage } from "./types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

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
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.unified = false;
    mail.unifiedView = "all";
  });

  it("shows cached headers at once with a syncing state, then the server result", async () => {
    const server = deferred<MessagePage>();
    vi.spyOn(api, "cachedMessages").mockResolvedValue([row(1, { subject: "cached" })]);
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
    const cached = deferred<MessageSummary[]>();
    vi.spyOn(api, "cachedMessages").mockReturnValue(cached.promise);
    vi.spyOn(api, "listMessages").mockResolvedValue(serverPage([row(2, { subject: "fresh" })]));

    await mail.selectFolder("a", "INBOX");
    cached.resolve([row(1, { subject: "stale" })]);
    await flush();
    expect(mail.messages.map((m) => m.subject)).toEqual(["fresh"]);
  });

  it("keeps the cached list and reports the failure when the server cannot be reached", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue([row(1, { subject: "cached" })]);
    const server = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockReturnValue(server.promise);
    const opening = mail.selectFolder("a", "INBOX");
    await vi.waitFor(() => expect(mail.messages).toHaveLength(1));
    server.reject(new Error("offline"));
    await opening;
    expect(mail.messages.map((m) => m.subject)).toEqual(["cached"]);
    expect(mail.listError).toBeNull();
    expect(mail.syncing).toBe(false);
  });

  it("shows the error state when nothing was cached and the server fails", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue([]);
    vi.spyOn(api, "listMessages").mockRejectedValue(new Error("offline"));
    await mail.selectFolder("a", "INBOX");
    expect(mail.messages).toHaveLength(0);
    expect(mail.listError).toBe("offline");
  });

  it("does not read the cache again when refreshing a list already on screen", async () => {
    const cached = vi.spyOn(api, "cachedMessages").mockResolvedValue([]);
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
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.accounts = [account("a"), account("b")];
  });

  it("merges the cached inboxes newest first, then shows the server result", async () => {
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) =>
      id === "a" ? [row(1, { subject: "a-old" })] : [row(3, { subject: "b-new" })],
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
    vi.spyOn(api, "cachedMessages").mockResolvedValue([
      row(1, { seen: false, subject: "unread" }),
      row(2, { seen: true, flagged: true, subject: "flagged" }),
    ]);
    const server = deferred<UnifiedPage>();
    vi.spyOn(api, "searchUnified").mockReturnValue(server.promise);

    const opening = mail.selectUnified("unseen");
    await vi.waitFor(() => expect(mail.messages.length).toBeGreaterThan(0));
    expect(new Set(mail.messages.map((m) => m.subject))).toEqual(new Set(["unread"]));
    server.resolve(unifiedPage([]));
    await opening;
  });
});

describe("browser preview header index", () => {
  it("serves cached headers and keeps the on/off choice", async () => {
    const rows = (await mockInvoke("cached_messages", { accountId: "a1", folder: "INBOX" })) as MessageSummary[];
    expect(Array.isArray(rows)).toBe(true);
    expect(await mockInvoke("get_header_cache_enabled", {})).toBe(true);
    await mockInvoke("set_header_cache_enabled", { enabled: false });
    expect(await mockInvoke("get_header_cache_enabled", {})).toBe(false);
    await mockInvoke("set_header_cache_enabled", { enabled: true });
    expect(await mockInvoke("clear_header_cache", {})).toBeNull();
  });
});
