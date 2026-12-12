import { beforeEach, describe, expect, it, vi } from "vitest";
import { api, PAGE_SIZE } from "./api";
import { permanentDeleteText } from "./delete-confirm";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { loadList } from "./mail/list";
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
});
