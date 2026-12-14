// @vitest-environment happy-dom
import { cleanup, render } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api, PAGE_SIZE } from "./api";
import MessageList from "./components/MessageList.svelte";
import { mail } from "./store.svelte";
import { mailChanged } from "./mail/accounts";
import { byNewest, rowAccountId } from "./mail/rows";
import { detailOf, raw, resetStore, select, typedError } from "./test-support";
import type { Account, CachedPage, MessagePage, ServerRow } from "./types";

const account = (id: string): Account => ({
  id,
  displayName: id,
  email: `${id}@example.com`,
  username: `${id}@example.com`,
  imap: { host: "imap.example.com", port: 993, security: "tls" },
  smtp: { host: "smtp.example.com", port: 465, security: "tls" },
  auth: "password",
});

const serverPage = (messages: ServerRow[]): MessagePage => ({
  folder: "INBOX",
  total: messages.length,
  page: 0,
  pageSize: PAGE_SIZE,
  uidValidity: 1,
  messages,
});

const cachedPage = (messages: ServerRow[], uidValidity = 1): CachedPage => ({
  uidValidity,
  messages: messages.map(({ to: _to, size: _size, ...rest }) => rest),
});

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

describe("progressive streaming unified inbox (S4-S6)", () => {
  afterEach(cleanup);

  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    mail.accounts.items = [account("a"), account("b")];
  });

  it("S4: healthy account renders live rows immediately while slow account keeps cached rows, then records typed failure", async () => {
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) =>
      id === "a"
        ? cachedPage([raw(1, { subject: "a-cached", date: "2025-01-01T10:00:00Z" })])
        : cachedPage([raw(2, { subject: "b-cached", date: "2025-01-01T09:00:00Z" })]),
    );
    const aServer = deferred<MessagePage>();
    const bServer = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockImplementation((id) => (id === "a" ? aServer.promise : bServer.promise));

    const opening = mail.selectUnified("all");
    await vi.waitFor(() => expect(mail.list.messages).toHaveLength(2));

    // Fast account A settles with live rows while slow account B is still pending.
    aServer.resolve({
      ...serverPage([raw(10, { subject: "a-live", date: "2025-01-02T10:00:00Z" })]),
      total: 1,
      uidValidity: 1,
    });
    await vi.waitFor(() => expect(mail.list.messages.some((m) => m.subject === "a-live" && m.state === "live")).toBe(true));

    // Account B's cached row must remain visible (no flicker) while B is still in flight.
    expect(mail.list.messages.map((m) => [rowAccountId(m), m.subject, m.state])).toEqual([
      ["a", "a-live", "live"],
      ["b", "b-cached", "display"],
    ]);

    // Slow account B fails with a typed host_paused error.
    bServer.reject(Object.assign(typedError("host_paused", "paused", "mail.b.com"), { retryAfter: 120 }));
    await opening;

    expect(mail.list.messages.map((m) => [rowAccountId(m), m.subject, m.state])).toEqual([
      ["a", "a-live", "live"],
      ["b", "b-cached", "display"],
    ]);
    expect(mail.list.unifiedFailures).toEqual([
      expect.objectContaining({ accountId: "b", kind: "host_paused", detail: "mail.b.com", retryAfter: 120 }),
    ]);
    expect(mail.list.listLoading).toBe(false);
  });

  it("S5: preserves optimistic flag toggle and delete on fast account A while slow account B resolves, and does not clip open/selected rows", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    const aServer = deferred<MessagePage>();
    const bServer = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockImplementation((id) => (id === "a" ? aServer.promise : bServer.promise));
    vi.spyOn(api, "getMessage").mockImplementation(async (r) => detailOf(r));
    vi.spyOn(api, "setFlag").mockReturnValue(deferred<null>().promise);
    const delA = deferred<null>();
    vi.spyOn(api, "deleteMessages").mockReturnValue(delA.promise);
    mail.accounts.folders = {
      a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }],
      b: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }],
    };

    const opening = mail.selectUnified("all");

    // Account A settles with 50 older messages.
    const aMsgs = Array.from({ length: PAGE_SIZE }, (_, i) =>
      raw(50 - i, { subject: `a-${50 - i}`, seen: false, date: new Date(2025, 0, 1, 0, 50 - i).toISOString() }),
    );
    aServer.resolve({ ...serverPage(aMsgs), total: PAGE_SIZE, uidValidity: 1 });
    await vi.waitFor(() => expect(mail.list.messages).toHaveLength(PAGE_SIZE));

    const firstA = mail.list.messages[0].id;
    const secondA = mail.list.messages[1].id;
    await mail.open(firstA);
    mail.selection.replace([firstA]);

    // Optimistically toggle seen on firstA and delete secondA while B is still pending.
    void mail.setSeen([firstA], true);
    const deleting = mail.deleteRows([secondA]);
    await vi.waitFor(() => {
      expect(mail.list.find(firstA)?.seen).toBe(true);
      expect(mail.list.find(secondA)).toBeUndefined();
    });

    // Account B settles with 50 NEWER messages.
    const bMsgs = Array.from({ length: PAGE_SIZE }, (_, i) =>
      raw(100 - i, { subject: `b-${100 - i}`, seen: false, date: new Date(2025, 0, 2, 0, 50 - i).toISOString() }),
    );
    bServer.resolve({ ...serverPage(bMsgs), total: PAGE_SIZE, uidValidity: 1 });
    await opening;

    // Optimistic mutations on A must still hold, and A's open/selected row must NOT be clipped away.
    expect(mail.list.find(firstA)?.seen).toBe(true);
    expect(mail.list.find(secondA)).toBeUndefined();
    expect(mail.reader.openKey).toBe(firstA);
    expect([...mail.selection.selected]).toEqual([firstA]);
    expect(mail.list.messages).toHaveLength(PAGE_SIZE * 2 - 1);

    // If the in-flight delete on A fails after B settled, A's row still rolls back cleanly.
    delA.reject(typedError("network", "offline"));
    await deleting;
    expect(mail.list.find(secondA)).toBeDefined();
    expect(mail.list.messages).toHaveLength(PAGE_SIZE * 2);
  });

  it("S6: mailChanged refreshes only the changed account in unified All Inboxes, and loadMore skips exhausted accounts", async () => {
    vi.useFakeTimers();
    try {
      vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
      const aPage0 = Array.from({ length: PAGE_SIZE }, (_, i) =>
        raw(200 - i, { date: new Date(2025, 0, 2, 0, 50 - i).toISOString() }),
      );
      const bPage0 = [raw(10, { date: new Date(2025, 0, 1, 0, 10).toISOString() })]; // < PAGE_SIZE => exhausted
      const aPage1 = [raw(150, { date: new Date(2025, 0, 1, 0, 1).toISOString() })];

      const listMock = vi.spyOn(api, "listMessages").mockImplementation(async (id, _folder, page) => {
        if (id === "a" && page === 0) return { ...serverPage(aPage0), total: PAGE_SIZE + 1, uidValidity: 1 };
        if (id === "a" && page === 1) return { ...serverPage(aPage1), total: PAGE_SIZE + 1, uidValidity: 1 };
        if (id === "b" && page === 0) return { ...serverPage(bPage0), total: 1, uidValidity: 1 };
        return serverPage([]);
      });

      await mail.selectUnified("all");
      expect(listMock).toHaveBeenCalledTimes(2);
      expect(mail.list.hasMore).toBe(true);

      // loadMore must only fetch account "a" (page 1), skipping exhausted account "b".
      listMock.mockClear();
      await mail.loadMore();
      expect(listMock).toHaveBeenCalledExactlyOnceWith("a", "INBOX", 1, PAGE_SIZE);
      expect(mail.list.hasMore).toBe(false);

      // mailChanged for "a" refreshes ONLY "a", never "b".
      listMock.mockClear();
      mailChanged(mail, "a", "INBOX");
      await vi.advanceTimersByTimeAsync(350);
      expect(listMock).toHaveBeenCalledExactlyOnceWith("a", "INBOX", 0, PAGE_SIZE);
    } finally {
      vi.useRealTimers();
    }
  });

  it("S4 (B4): fast account with 50 cached rows does not clip slow account's older cached row", async () => {
    const aCached = Array.from({ length: PAGE_SIZE }, (_, i) =>
      raw(50 - i, { subject: `a-cached-${50 - i}`, date: new Date(2025, 1, 1, 0, 50 - i).toISOString() }),
    );
    const bCached = [raw(1, { subject: "b-cached", date: "2025-01-01T09:00:00Z" })];
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) =>
      id === "a" ? cachedPage(aCached) : cachedPage(bCached),
    );
    const aServer = deferred<MessagePage>();
    const bServer = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockImplementation((id) => (id === "a" ? aServer.promise : bServer.promise));

    const opening = mail.selectUnified("all");
    await vi.waitFor(() => expect(mail.list.messages).toHaveLength(PAGE_SIZE + 1));

    aServer.resolve({
      ...serverPage([raw(100, { subject: "a-live", date: "2025-02-02T10:00:00Z" })]),
      total: 1,
      uidValidity: 1,
    });
    await vi.waitFor(() => expect(mail.list.messages.some((m) => m.subject === "a-live" && m.state === "live")).toBe(true));

    expect(mail.list.messages.some((m) => rowAccountId(m) === "b" && m.subject === "b-cached" && m.state === "display")).toBe(true);

    bServer.resolve({ ...serverPage([]), total: 0, uidValidity: 1 });
    await opening;
  });

  it("S5 (B2a+B2b): failed delete on A rolls back sorted with exact total after B settles with newer rows, without duplicate date groups", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    const aServer = deferred<MessagePage>();
    const bServer = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockImplementation((id) => (id === "a" ? aServer.promise : bServer.promise));
    const delA = deferred<null>();
    vi.spyOn(api, "deleteMessages").mockReturnValue(delA.promise);
    mail.accounts.folders = {
      a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }],
      b: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }],
    };

    const opening = mail.selectUnified("all");
    aServer.resolve({
      ...serverPage([raw(1, { subject: "a-jan", date: "2025-01-10T10:00:00Z" })]),
      total: 1,
      uidValidity: 1,
    });
    await vi.waitFor(() => expect(mail.list.messages).toHaveLength(1));
    const rowA = mail.list.messages[0];

    const deleting = mail.deleteRows([rowA.id]);
    await vi.waitFor(() => expect(mail.list.messages).toHaveLength(0));

    bServer.resolve({
      ...serverPage([
        raw(2, { subject: "b-feb-2", date: "2025-02-10T10:00:00Z" }),
        raw(1, { subject: "b-feb-1", date: "2025-02-09T10:00:00Z" }),
      ]),
      total: 2,
      uidValidity: 1,
    });
    await opening;

    delA.reject(typedError("network", "offline"));
    await deleting;

    expect(mail.list.messages).toHaveLength(3);
    expect(mail.list.total).toBe(3);
    expect(mail.list.messages.map((m) => m.id)).toEqual([...mail.list.messages].sort(byNewest).map((m) => m.id));
    expect(() => render(MessageList)).not.toThrow();
  });

  it("S5 (B2c): stale delete rollback does not resurrect row after mail.refresh() advances UIDVALIDITY", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    let aValidity = 5;
    vi.spyOn(api, "listMessages").mockImplementation(async (id) => {
      if (id === "a") {
        return {
          ...serverPage([raw(aValidity === 5 ? 10 : 11, { subject: `a-v${aValidity}`, date: "2025-02-01T10:00:00Z" })]),
          total: 1,
          uidValidity: aValidity,
        };
      }
      return {
        ...serverPage([raw(20, { subject: "b-live", date: "2025-01-01T10:00:00Z" })]),
        total: 1,
        uidValidity: 1,
      };
    });
    const delA = deferred<null>();
    vi.spyOn(api, "deleteMessages").mockReturnValue(delA.promise);
    mail.accounts.folders = {
      a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }],
      b: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }],
    };

    await mail.selectUnified("all");
    const rowAv5 = mail.list.messages.find((m) => rowAccountId(m) === "a")!;
    expect(rowAv5.state === "live" && rowAv5.ref.uidValidity).toBe(5);

    const deleting = mail.deleteRows([rowAv5.id]);
    await vi.waitFor(() => expect(mail.list.find(rowAv5.id)).toBeUndefined());

    aValidity = 6;
    await mail.refresh();

    delA.reject(typedError("network", "offline"));
    await deleting;

    expect(mail.list.find(rowAv5.id)).toBeUndefined();
    expect(mail.list.messages.some((m) => rowAccountId(m) === "a" && m.state === "live" && m.ref.uidValidity === 6)).toBe(true);
  });

  it("S5/S6 (B1+B3): loadMoreUnifiedAll keeps byNewest order without duplicate date groups, and mailChanged preserves exhausted state", async () => {
    vi.useFakeTimers();
    try {
      vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
      const aPage0 = Array.from({ length: PAGE_SIZE }, (_, i) =>
        raw(200 - i, { subject: `a-${200 - i}`, date: new Date(2025, 1, 20, 0, 50 - i).toISOString() }),
      );
      const aPage1 = Array.from({ length: PAGE_SIZE }, (_, i) =>
        raw(150 - i, { subject: `a-${150 - i}`, date: new Date(2025, 1, 10, 0, 50 - i).toISOString() }),
      );
      const bPage0 = [raw(1, { subject: "b-jan", date: "2025-01-15T10:00:00Z" })];

      vi.spyOn(api, "listMessages").mockImplementation(async (id, _folder, page) => {
        if (id === "a" && page === 0) return { ...serverPage(aPage0), total: 100, uidValidity: 1 };
        if (id === "a" && page === 1) return { ...serverPage(aPage1), total: 100, uidValidity: 1 };
        if (id === "b" && page === 0) return { ...serverPage(bPage0), total: 1, uidValidity: 1 };
        return serverPage([]);
      });

      await mail.selectUnified("all");
      await mail.loadMore();

      expect(mail.list.messages).toHaveLength(101);
      expect(mail.list.messages.map((m) => m.id)).toEqual([...mail.list.messages].sort(byNewest).map((m) => m.id));
      expect(() => render(MessageList)).not.toThrow();
      expect(mail.list.hasMore).toBe(false);

      mailChanged(mail, "a", "INBOX");
      await vi.advanceTimersByTimeAsync(350);
      expect(mail.list.hasMore).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("S5 (B2): rowIndex and selection stay accurate after sorted undo, and single-account refresh invalidates only that account's rollback", async () => {
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    let aVal = 1;
    vi.spyOn(api, "listMessages").mockImplementation(async (id) => {
      if (id === "a") return { ...serverPage([raw(1, { subject: `a-v${aVal}`, date: "2025-01-10T10:00:00Z" })]), total: 1, uidValidity: aVal };
      return { ...serverPage([raw(2, { subject: "b-feb", date: "2025-02-10T10:00:00Z" })]), total: 1, uidValidity: 1 };
    });
    const delA = deferred<null>();
    const delB = deferred<null>();
    vi.spyOn(api, "deleteMessages").mockImplementation((refs) => (refs[0].accountId === "a" ? delA.promise : delB.promise));
    mail.accounts.folders = {
      a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }],
      b: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }],
    };

    await mail.selectUnified("all");
    const rowB = mail.list.messages[0];
    const rowA = mail.list.messages[1];
    select(mail, [rowA.id, rowB.id]);

    const pDelA = mail.deleteRows([rowA.id]);
    const pDelB = mail.deleteRows([rowB.id]);
    await vi.waitFor(() => expect(mail.list.messages).toHaveLength(0));

    aVal = 2;
    await mail.refreshUnifiedAccount("a");

    delA.reject(typedError("network", "offline"));
    delB.reject(typedError("network", "offline"));
    await Promise.all([pDelA, pDelB]);

    expect(mail.list.find(rowA.id)).toBeUndefined();
    expect(mail.list.find(rowB.id)?.id).toBe(rowB.id);
    expect([...mail.selection.selected]).toEqual([rowB.id]);
    expect(mail.list.total).toBe(2);
  });

  it("S5/S6 (B3): UIDVALIDITY change during mailChanged after loadMore resets nextPage to 1 instead of skipping page 1", async () => {
    vi.useFakeTimers();
    try {
      vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
      let aVal = 1;
      const makeRange = (high: number, count: number, prefix: string) =>
        Array.from({ length: count }, (_, i) =>
          raw(high - i, { subject: `${prefix}-${high - i}`, date: new Date(2025, 0, 10, 0, 0, high - i).toISOString() }),
        );

      const listMock = vi.spyOn(api, "listMessages").mockImplementation(async (id, _folder, page) => {
        if (id === "b") return { ...serverPage([raw(1, { date: "2025-01-01T00:00:00Z" })]), total: 1, uidValidity: 1, page };
        if (page === 0) return { ...serverPage(makeRange(120, 50, `v${aVal}`)), total: 120, uidValidity: aVal, page: 0 };
        if (page === 1) return { ...serverPage(makeRange(70, 50, `v${aVal}`)), total: 120, uidValidity: aVal, page: 1 };
        if (page === 2) return { ...serverPage(makeRange(20, 20, `v${aVal}`)), total: 120, uidValidity: aVal, page: 2 };
        return { ...serverPage([]), total: 120, uidValidity: aVal, page };
      });

      await mail.selectUnified("all");
      await mail.loadMore();
      expect(mail.list.unifiedAccounts.get("a")?.nextPage).toBe(2);

      aVal = 2;
      mailChanged(mail, "a", "INBOX");
      await vi.advanceTimersByTimeAsync(350);

      listMock.mockClear();
      await mail.loadMore();
      expect(listMock).toHaveBeenCalledExactlyOnceWith("a", "INBOX", 1, PAGE_SIZE);
    } finally {
      vi.useRealTimers();
    }
  });

  it("S4 (B4): showCachedUnified does not inject ghost display rows for an empty account that already settled live", async () => {
    const cacheGate = deferred<void>();
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) => {
      await cacheGate.promise;
      return id === "a"
        ? cachedPage([raw(1, { subject: "a-stale-cached", date: "2025-01-02T10:00:00Z" })])
        : cachedPage([raw(2, { subject: "b-cached", date: "2025-01-01T09:00:00Z" })]);
    });
    const aServer = deferred<MessagePage>();
    const bServer = deferred<MessagePage>();
    vi.spyOn(api, "listMessages").mockImplementation((id) => (id === "a" ? aServer.promise : bServer.promise));

    const opening = mail.selectUnified("all");

    aServer.resolve({ ...serverPage([]), total: 0, uidValidity: 1 });
    await vi.waitFor(() => expect(mail.list.unifiedAccounts.get("a")?.status).toBe("live"));

    cacheGate.resolve();
    await vi.waitFor(() => expect(mail.list.messages.some((m) => rowAccountId(m) === "b")).toBe(true));

    bServer.resolve({ ...serverPage([raw(20, { subject: "b-live", date: "2025-01-03T10:00:00Z" })]), total: 1, uidValidity: 1 });
    await opening;

    expect(mail.list.messages.map((m) => [rowAccountId(m), m.subject, m.state])).toEqual([["b", "b-live", "live"]]);
  });
});
