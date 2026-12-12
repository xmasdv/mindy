import { beforeEach, describe, expect, it, vi } from "vitest";
import { api, PAGE_SIZE } from "./api";
import { permanentDeleteText } from "./delete-confirm";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { loadList, loadMore } from "./mail/list";
import { mailChanged } from "./mail/accounts";
import { cachedRow, keysOf, live, raw, refOfRow, resetStore, select, unifiedRaw } from "./test-support";
import { refKey, type Folder, type FolderRole, type ServerRow } from "./types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

/** Server rows with a date so that a higher uid is newer. */
const row = (uid: number, extra: Partial<ServerRow> = {}) => raw(uid, { date: new Date(2024, 0, 1, 0, uid).toISOString(), seen: true, ...extra });
const liveRow = (uid: number) => live("a", "INBOX", uid, 1, { date: new Date(2024, 0, 1, 0, uid).toISOString(), seen: true });

function seedFolder(uids: number[]) {
  vi.restoreAllMocks();
  resetStore(mail);
  mail.list.unified = false;
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.list.listValidity = 1;
  mail.list.messages = uids.map(liveRow);
  mail.list.total = uids.length;
  mail.list.page = 1;
  vi.spyOn(mail, "refreshStatus").mockResolvedValue();
  vi.spyOn(toasts, "error").mockImplementation(() => 0);
}

describe("background refresh of the open folder", () => {
  it("merges the fresh first page: later pages, the open message and the selection stay", async () => {
    // Two pages were loaded (uids 100..51); the first page is 100..76 (25 rows) in this test's terms.
    const all = Array.from({ length: 50 }, (_, i) => 100 - i);
    seedFolder(all);
    const oldKeys = keysOf(mail.list.messages);
    mail.reader.openKey = oldKeys[40];
    mail.reader.openRef = refOfRow(mail.list.messages[40]);
    mail.reader.detail = { subject: "open" } as never;
    select(mail, [oldKeys[45]]);
    const page = [101, ...all.slice(0, PAGE_SIZE - 1)].map((u) => row(u)); // one new message pushes the oldest of page 1 out
    vi.spyOn(api, "listMessages").mockResolvedValue({ messages: page, total: 51, uidValidity: 1 } as never);
    await loadList(mail, false, true);
    expect(mail.list.messages).toHaveLength(51);
    expect(mail.list.messages[0].id).toBe(liveRow(101).id);
    expect(mail.reader.openKey).toBe(oldKeys[40]);
    expect(mail.reader.detail).not.toBeNull();
    expect([...mail.selection.selected]).toEqual([oldKeys[45]]);
    expect(mail.list.page).toBe(1);
    expect(mail.list.total).toBe(51);
  });

  it("drops rows of page 1's range that the server no longer has", async () => {
    seedFolder([5, 4, 3, 2, 1]);
    vi.spyOn(api, "listMessages").mockResolvedValue({ messages: [5, 4, 2, 1].map((u) => row(u)), total: 4, uidValidity: 1 } as never);
    await loadList(mail, false, true);
    expect(mail.list.messages.map((m) => m.id)).toEqual([5, 4, 2, 1].map((u) => liveRow(u).id));
    expect(mail.list.page).toBe(0);
  });

  it("a plain load still replaces the list (previous behaviour)", async () => {
    const all = Array.from({ length: PAGE_SIZE + 5 }, (_, i) => 100 - i);
    seedFolder(all);
    vi.spyOn(api, "listMessages").mockResolvedValue({ messages: all.slice(0, PAGE_SIZE).map((u) => row(u)), total: all.length, uidValidity: 1 } as never);
    await loadList(mail);
    expect(mail.list.messages).toHaveLength(PAGE_SIZE);
    expect(mail.list.page).toBe(0);
  });

  it("a new folder generation replaces the list instead of mixing generations", async () => {
    const all = Array.from({ length: PAGE_SIZE + 5 }, (_, i) => 100 - i);
    seedFolder(all);
    vi.spyOn(api, "listMessages").mockResolvedValue({ messages: [row(7)], total: 1, uidValidity: 2 } as never);
    await loadList(mail, false, true);
    expect(mail.list.messages).toHaveLength(1);
  });

  it("cached (display) rows are replaced outright", async () => {
    seedFolder([]);
    mail.list.messages = [cachedRow("a", "INBOX", 3, 1)];
    vi.spyOn(api, "listMessages").mockResolvedValue({ messages: [row(3), row(4)], total: 2, uidValidity: 1 } as never);
    await loadList(mail, false, true);
    expect(mail.list.messages.every((m) => m.state === "live")).toBe(true);
    expect(mail.list.messages).toHaveLength(2);
  });

  it("the new-mail event merges instead of replacing", async () => {
    vi.useFakeTimers();
    try {
      const all = Array.from({ length: PAGE_SIZE + 5 }, (_, i) => 100 - i);
      seedFolder(all);
      const listed = vi.spyOn(api, "listMessages").mockResolvedValue({ messages: all.slice(0, PAGE_SIZE).map((u) => row(u)), total: all.length, uidValidity: 1 } as never);
      mailChanged(mail, "a", "INBOX");
      await vi.advanceTimersByTimeAsync(400);
      expect(listed).toHaveBeenCalledTimes(1);
      expect(mail.list.messages).toHaveLength(PAGE_SIZE + 5);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("mixed selection delete prompt", () => {
  beforeEach(() => {
    seedFolder([]);
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [live("a", "INBOX", 1, 1, { seen: true }), live("a", "Trash", 2, 1, { seen: true }), live("a", "Trash", 3, 1, { seen: true })];
    const f = (path: string, role: FolderRole | null): Folder => ({ path, name: path, delimiter: "/", role, selectable: true });
    mail.accounts.folders = { a: [f("INBOX", null), f("Trash", "trash")] };
  });

  it("counts only the rows that will be deleted for good and says the rest go to Trash", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("deleted" as never);
    await mail.requestDelete(keysOf(mail.list.messages));
    expect(del).not.toHaveBeenCalled();
    expect(mail.pendingDeleteCounts).toEqual({ permanent: 2, moved: 1 });
    const text = permanentDeleteText(2, 1);
    expect(text.message.en).toBe("Permanently delete 2 messages. This can't be undone. The other 1 will be moved to Trash.");
    expect(text.message.es).toBe("Eliminar definitivamente 2 correos. No se puede deshacer. El otro se moverá a la papelera.");
    expect(text.confirm.en).toBe("Delete 2");
  });

  it("a prompt with only Trash rows is unchanged", async () => {
    await mail.requestDelete(keysOf(mail.list.messages.slice(1)));
    expect(mail.pendingDeleteCounts).toEqual({ permanent: 2, moved: 0 });
    expect(permanentDeleteText(2).message.en).toBe("Permanently delete 2 messages. This can't be undone.");
  });
});

describe("syncFirst", () => {
  it("tells the user when fewer rows resolve than were asked for (never a silent no-op)", async () => {
    seedFolder([1, 2]);
    const gone = liveRow(9).id;
    const keys = [...keysOf(mail.list.messages), gone];
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("trashed" as never);
    await mail.deleteRows(keys);
    expect(del).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledWith("The list changed before this ran, so nothing was changed.");
    expect(mail.list.messages).toHaveLength(2);
  });
});

describe("background refresh of the unified list", () => {
  it("a folder whose generation changed replaces the list and adopts the fresh cursor instead of merging", async () => {
    seedFolder([]);
    mail.list.unified = true;
    mail.list.unifiedView = "all";
    mail.list.current = null;
    const old = Array.from({ length: 10 }, (_, i) => live("a", "INBOX", 100 - i, 1, { date: new Date(2024, 0, 1, 0, 100 - i).toISOString(), seen: true }));
    mail.list.messages = old;
    mail.list.unifiedCursor = "old-cursor" as never;
    const fresh = [7, 6].map((u) => unifiedRaw("a", "INBOX", u, 2, { date: new Date(2024, 0, 1, 0, u).toISOString(), seen: true }));
    vi.spyOn(api, "listUnifiedInbox").mockResolvedValue({ messages: fresh, total: 2, cursor: "fresh-cursor", failures: [] } as never);
    await loadList(mail, false, true);
    expect(mail.list.messages.map((m) => m.id)).toEqual(fresh.map((f) => refKey({ accountId: "a", folder: "INBOX", uidValidity: 2, uid: f.uid })));
    expect(mail.list.unifiedCursor).toBe("fresh-cursor");
  });

  it("the same generation still merges and keeps the loaded pages", async () => {
    seedFolder([]);
    mail.list.unified = true;
    mail.list.unifiedView = "all";
    mail.list.current = null;
    const date = (u: number) => new Date(2024, 0, 1, 0, u).toISOString();
    mail.list.messages = [100, 99, 98, 50].map((u) => live("a", "INBOX", u, 1, { date: date(u), seen: true }));
    mail.list.unifiedCursor = "old-cursor" as never;
    const fresh = [101, 100, 99].map((u) => unifiedRaw("a", "INBOX", u, 1, { date: date(u), seen: true }));
    vi.spyOn(api, "listUnifiedInbox").mockResolvedValue({ messages: fresh, total: 5, cursor: "fresh-cursor", failures: [] } as never);
    await loadList(mail, false, true);
    expect(mail.list.messages).toHaveLength(5);
    expect(mail.list.unifiedCursor).toBe("old-cursor");
  });

  it("loadMore after a merged background refresh continues cleanly across page boundaries with no gaps or duplicates", async () => {
    // Single-folder: 2 pages loaded (uids 200..101), then 3 messages in page 1 are deleted on the server.
    // Server now has 197 messages: 200, 196..1.
    const serverUids = [200, ...Array.from({ length: 196 }, (_, i) => 196 - i)];
    seedFolder(Array.from({ length: 2 * PAGE_SIZE }, (_, i) => 200 - i));
    mail.list.total = 200;
    mail.list.page = 1;
    const listMock = vi.spyOn(api, "listMessages").mockImplementation(async (_acc, _folder, page, pageSize = PAGE_SIZE) => {
      const start = page * pageSize;
      const slice = serverUids.slice(start, start + pageSize).map((u) => row(u));
      return { folder: "INBOX", total: serverUids.length, page, pageSize, uidValidity: 1, messages: slice };
    });

    // Background refresh merges page 1 (50 rows) with kept older rows (47 rows) -> 97 rows total.
    await loadList(mail, false, true);
    expect(mail.list.messages).toHaveLength(97);

    // Load more must NOT skip uids 100, 99, 98 (which sit at indices 97..99 on the server) and must not duplicate.
    await loadMore(mail);
    await loadMore(mail);
    const loadedUids = mail.list.messages.map((m) => (m.state === "live" ? m.ref.uid : m.uid));
    expect(new Set(loadedUids).size).toBe(loadedUids.length);
    expect(loadedUids).toContain(100);
    expect(loadedUids).toContain(99);
    expect(loadedUids).toContain(98);
    expect(loadedUids).toEqual(serverUids.slice(0, loadedUids.length));
    listMock.mockRestore();

    // Unified view: account "a" has 4 rows loaded, account "b" has 2 rows loaded; 1 new arrives in "a".
    seedFolder([]);
    mail.list.unified = true;
    mail.list.unifiedView = "all";
    mail.list.current = null;
    const date = (u: number) => new Date(2024, 0, 1, 0, u).toISOString();
    mail.list.messages = [
      live("a", "INBOX", 100, 1, { date: date(100), seen: true }),
      live("a", "INBOX", 99, 1, { date: date(99), seen: true }),
      live("b", "INBOX", 98, 1, { date: date(98), seen: true }),
      live("b", "INBOX", 97, 1, { date: date(97), seen: true }),
      live("a", "INBOX", 96, 1, { date: date(96), seen: true }),
      live("a", "INBOX", 95, 1, { date: date(95), seen: true }),
    ];
    mail.list.unifiedCursor = { a: 4, b: 2 };
    const freshUnified = [
      unifiedRaw("a", "INBOX", 101, 1, { date: date(101), seen: true }),
      unifiedRaw("a", "INBOX", 100, 1, { date: date(100), seen: true }),
      unifiedRaw("a", "INBOX", 99, 1, { date: date(99), seen: true }),
      unifiedRaw("b", "INBOX", 98, 1, { date: date(98), seen: true }),
    ];
    const unifiedSpy = vi.spyOn(api, "listUnifiedInbox")
      .mockResolvedValueOnce({ messages: freshUnified, total: 9, cursor: { a: 3, b: 1 }, failures: [] })
      .mockResolvedValueOnce({
        messages: [unifiedRaw("a", "INBOX", 94, 1, { date: date(94), seen: true })],
        total: 9,
        cursor: null,
        failures: [],
      });
    await loadList(mail, false, true);
    expect(mail.list.unifiedCursor).toEqual({ a: 5, b: 2 });
    await loadMore(mail);
    expect(unifiedSpy).toHaveBeenLastCalledWith({ a: 5, b: 2 });
  });

  it("loadMore advances past an overlapping page when unrefreshed arrivals shift the server window", async () => {
    // 1 page loaded (uids 100..51), then 50 new messages arrive on the server without a refresh.
    const serverUids = Array.from({ length: 3 * PAGE_SIZE }, (_, i) => 150 - i);
    seedFolder(Array.from({ length: PAGE_SIZE }, (_, i) => 100 - i));
    mail.list.total = serverUids.length;
    mail.list.page = 0;
    const listMock = vi.spyOn(api, "listMessages").mockImplementation(async (_acc, _folder, page, pageSize = PAGE_SIZE) => {
      const start = page * pageSize;
      const slice = serverUids.slice(start, start + pageSize).map((u) => row(u));
      return { folder: "INBOX", total: serverUids.length, page, pageSize, uidValidity: 1, messages: slice };
    });

    // First loadMore hits page 1 (uids 100..51 — all already known).
    await loadMore(mail);
    expect(listMock).toHaveBeenLastCalledWith("a", "INBOX", 1, PAGE_SIZE);
    expect(mail.list.messages).toHaveLength(PAGE_SIZE);

    // Second loadMore must advance to page 2 (uids 50..1) instead of looping on page 1.
    await loadMore(mail);
    expect(listMock).toHaveBeenLastCalledWith("a", "INBOX", 2, PAGE_SIZE);
    expect(mail.list.messages).toHaveLength(2 * PAGE_SIZE);
  });
});
