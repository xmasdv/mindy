import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { selectRow } from "./selection";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import type { MessageSummary } from "./types";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string, es: string) => locale.value === "en" ? en : es,
  currentLocale: () => locale.value,
}));

describe("message selection", () => {
  const rows = [10, 20, 30, 40];
  it("replaces the selection on an ordinary click", () => {
    expect(selectRow(rows, [10, 20], 10, 30, false, false)).toEqual({ selected: [30], anchor: 30 });
  });
  it("toggles rows without changing the others", () => {
    expect(selectRow(rows, [10], 10, 30, true, false)).toEqual({ selected: [10, 30], anchor: 30 });
    expect(selectRow(rows, [10, 30], 30, 10, true, false)).toEqual({ selected: [30], anchor: 10 });
  });
  it("selects an inclusive range in either direction", () => {
    expect(selectRow(rows, [20], 20, 40, false, true)).toEqual({ selected: [20, 30, 40], anchor: 20 });
    expect(selectRow(rows, [40], 40, 20, false, true)).toEqual({ selected: [20, 30, 40], anchor: 40 });
  });
  it("does not select nonexistent rows and recovers from a missing anchor", () => {
    expect(selectRow(rows, [10], 10, 99, false, false)).toEqual({ selected: [10], anchor: 10 });
    expect(selectRow(rows, [], 99, 20, false, true)).toEqual({ selected: [20], anchor: 20 });
  });
});

const row = (accountId: string, folder: string, uid: number, rowId: number): MessageSummary => ({
  accountId, folder, uid, rowId, subject: `Message ${rowId}`, from: [], to: [], date: null,
  seen: false, flagged: false, answered: false, size: 0, uidValidity: 1,
});

describe("shared selection actions", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    locale.value = "en";
    mail.unified = true;
    mail.current = null;
    mail.messages = [row("a", "INBOX", 1, 101), row("b", "INBOX", 1, 102), row("a", "Other", 2, 103), row("a", "INBOX", 3, 104)];
    mail.total = 4;
    mail.selectedRows = [];
    mail.selectionAnchor = null;
    mail.folders = { a: [{ path: "Target", name: "Target", delimiter: "/", role: null, selectable: true }] };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
  });

  it("reports notification failures in Spanish and restores the setting", async () => {
    locale.value = "es-419";
    mail.notificationsEnabled = true;
    vi.spyOn(api, "setNotificationsEnabled").mockRejectedValue(new Error("offline"));
    await mail.setNotifications(false);
    expect(mail.notificationsEnabled).toBe(true);
    expect(toasts.error).toHaveBeenCalledWith("No se pudieron cambiar las notificaciones: offline");
  });

  it("reports sound failures in Spanish and restores the setting", async () => {
    locale.value = "es-419";
    mail.notificationSound = true;
    vi.spyOn(api, "setNotificationSound").mockRejectedValue(new Error("offline"));
    await mail.setNotificationSound(false);
    expect(mail.notificationSound).toBe(true);
    expect(toasts.error).toHaveBeenCalledWith("No se pudo cambiar el sonido de las notificaciones: offline");
  });

  it("saves the sound setting and defaults to on", async () => {
    locale.value = "en";
    expect(mail.notificationSound).toBe(true);
    const save = vi.spyOn(api, "setNotificationSound").mockResolvedValue(null);
    await mail.setNotificationSound(false);
    expect(save).toHaveBeenCalledWith(false);
    expect(mail.notificationSound).toBe(false);
    expect(toasts.error).not.toHaveBeenCalled();
    mail.notificationSound = true;
  });

  it("distinguishes clicks and drags and clears cancelled pointers", async () => {
    const move = vi.spyOn(mail, "moveSelected").mockResolvedValue();
    mail.beginPointerMove(101, 1, 0, 0);
    expect(mail.updatePointerMove(1, 3, 0)).toBe(false);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(move).not.toHaveBeenCalled();
    mail.beginPointerMove(101, 2, 0, 0);
    expect(mail.updatePointerMove(2, 10, 0)).toBe(true);
    expect(mail.dragRows).toEqual([101]);
    mail.cancelPointerMove(2);
    expect(mail.dragRows).toEqual([]);
    await mail.endPointerMove(2, { accountId: "a", folder: "Target" });
    expect(move).not.toHaveBeenCalled();
  });

  it("only moves a drag to a selectable folder of a known account", async () => {
    const move = vi.spyOn(mail, "moveSelected").mockResolvedValue();
    mail.messages = mail.messages.map((m) => ({ ...m, uidValidity: 1 }));
    mail.folders = { ...mail.folders, b: [{ path: "NoSelect", name: "NoSelect", delimiter: "/", role: null, selectable: false }] };
    for (const target of [null, { accountId: "b", folder: "NoSelect" }, { accountId: "c", folder: "Target" }, { accountId: "a", folder: "Missing" }]) {
      mail.beginPointerMove(101, 1, 0, 0);
      mail.updatePointerMove(1, 10, 0);
      await mail.endPointerMove(1, target);
    }
    expect(move).not.toHaveBeenCalled();
    mail.selectedRows = [101, 102];
    mail.beginPointerMove(101, 1, 0, 0);
    mail.updatePointerMove(1, 10, 0);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(move).toHaveBeenCalledExactlyOnceWith("a", "Target", [101, 102]);
    move.mockClear();
    mail.selectedRows = [101];
    mail.beginPointerMove(101, 1, 0, 0);
    mail.updatePointerMove(1, 10, 0);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(move).toHaveBeenCalledExactlyOnceWith("a", "Target", [101]);
    expect(mail.dragRows).toEqual([]);
  });

  it("ordinary click opens the row without starting a multi-selection", () => {
    const open = vi.spyOn(mail, "open").mockImplementation(async (row) => { mail.openUid = row; });
    mail.clickRow(101, false, false);
    expect(mail.selectedRows).toEqual([]);
    expect(open).toHaveBeenCalledExactlyOnceWith(101);
    mail.clickRow(102, true, false);
    expect(mail.selectedRows).toEqual([101, 102]);
    expect(open).toHaveBeenCalledTimes(1);
    mail.clickRow(104, false, true);
    expect(mail.selectedRows).toEqual([102, 103, 104]);
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("marks grouped identities, reports failures and leaves unrelated rows unchanged", async () => {
    const flag = vi.spyOn(api, "setFlag").mockImplementation(async (account) => {
      if (account === "b") throw new Error("offline");
      return null;
    });
    mail.selectedRows = [101, 102, 103];
    await mail.setSelectedSeen(true);
    expect(flag).toHaveBeenCalledWith("a", "INBOX", [1], "seen", true);
    expect(flag).toHaveBeenCalledWith("b", "INBOX", [1], "seen", true);
    expect(flag).toHaveBeenCalledWith("a", "Other", [2], "seen", true);
    expect(mail.messages.map((m) => m.seen)).toEqual([true, false, true, false]);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("offline"));
    await mail.setSelectedSeen(false);
    expect(flag).toHaveBeenCalledWith("a", "INBOX", [1], "seen", false);
  });

  it.each(["archive", "junk"] as const)("moves selected same-UID messages to each account's advertised %s folder", async (role) => {
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    mail.folders = {
      a: [{ path: "A special", name: "A", delimiter: null, role, selectable: true }],
      b: [{ path: "B special", name: "B", delimiter: null, role, selectable: true }],
    };
    mail.selectedRows = [101, 102];
    await mail.moveToSpecial(role);
    expect(move).toHaveBeenCalledTimes(2);
    expect(move).toHaveBeenCalledWith("a", "INBOX", [1], "A special", 1);
    expect(move).toHaveBeenCalledWith("b", "INBOX", [1], "B special", 1);
    expect(mail.messages.map((m) => m.rowId)).toEqual([103, 104]);
    expect(mail.selectedRows).toEqual([]);
    expect(mail.total).toBe(2);
  });

  it.each(["archive", "junk"] as const)("reports a missing %s folder without moving or changing that account's messages", async (role) => {
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    mail.folders = {
      a: [{ path: "A special", name: "A", delimiter: null, role, selectable: true }],
      b: [{ path: "named like a target", name: "Archive", delimiter: null, role: null, selectable: true }],
    };
    const ask = vi.spyOn(mail, "askForRole").mockResolvedValue(false);
    mail.selectedRows = [101, 102];
    await mail.moveToSpecial(role);
    // The user is asked which folder it is; cancelling leaves that account's mail untouched.
    expect(ask).toHaveBeenCalledExactlyOnceWith("b", role);
    expect(move).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1], "A special", 1);
    expect(mail.messages.map((m) => m.rowId)).toEqual([102, 103, 104]);
    expect(mail.selectedRows).toEqual([102]);
    expect(mail.total).toBe(3);
  });

  it("reports folder discovery failure distinctly without moving or changing the selection", async () => {
    vi.spyOn(api, "listFolders").mockRejectedValue(new Error("offline"));
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    mail.selectedRows = [102];
    await mail.moveToSpecial("archive");
    expect(move).not.toHaveBeenCalled();
    expect(mail.messages.map((m) => m.rowId)).toEqual([101, 102, 103, 104]);
    expect(mail.selectedRows).toEqual([102]);
    expect(mail.total).toBe(4);
    expect(toasts.error).toHaveBeenCalledWith("Could not load folders for account b: offline. Retry loading folders.");
  });

  it("reports folder discovery failure in Spanish without changing selection", async () => {
    locale.value = "es-419";
    vi.spyOn(api, "listFolders").mockRejectedValue(new Error("offline"));
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    mail.selectedRows = [102];
    await mail.moveToSpecial("archive");
    expect(move).not.toHaveBeenCalled();
    expect(mail.selectedRows).toEqual([102]);
    expect(toasts.error).toHaveBeenCalledWith("No se pudieron cargar las carpetas de la cuenta b: offline. Intenta cargar las carpetas nuevamente.");
  });

  it.each([false, true])("cancels deferred discovery after navigation (return to original: %s)", async (returnToOriginal) => {
    let resolve!: (folders: Awaited<ReturnType<typeof api.listFolders>>) => void;
    vi.spyOn(api, "listFolders").mockReturnValue(new Promise((done) => { resolve = done; }));
    vi.spyOn(mail, "loadList").mockResolvedValue();
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    mail.selectedRows = [102];
    const pending = mail.moveToSpecial("archive");
    await mail.selectFolder("b", "Other");
    if (returnToOriginal) await mail.selectUnified();
    mail.messages = [row("b", "INBOX", 1, 102)];
    mail.selectedRows = [102];
    mail.total = 1;
    resolve([{ path: "Archive", name: "Archive", delimiter: null, role: "archive", selectable: true }]);
    await pending;
    expect(move).not.toHaveBeenCalled();
    expect(mail.messages.map((m) => m.rowId)).toEqual([102]);
    expect(mail.selectedRows).toEqual([102]);
    expect(mail.total).toBe(1);
    expect(toasts.error).not.toHaveBeenCalled();
  });

  it("loads an uncached account's folders and uses only selectable advertised roles", async () => {
    const list = vi.spyOn(api, "listFolders").mockResolvedValue([
      { path: "Hidden", name: "Hidden", delimiter: null, role: "junk", selectable: false },
      { path: "Spam", name: "Spam", delimiter: null, role: "junk", selectable: true },
    ]);
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    mail.selectedRows = [102];
    await mail.moveToSpecial("junk");
    expect(list).toHaveBeenCalledExactlyOnceWith("b");
    expect(move).toHaveBeenCalledExactlyOnceWith("b", "INBOX", [1], "Spam", 1);
  });

  it("moves only the opened row when one is explicitly supplied", async () => {
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    mail.folders = { b: [{ path: "B archive", name: "B", delimiter: null, role: "archive", selectable: true }] };
    mail.selectedRows = [101, 102];
    await mail.moveToSpecial("archive", [102]);
    expect(move).toHaveBeenCalledExactlyOnceWith("b", "INBOX", [1], "B archive", 1);
    expect(mail.selectedRows).toEqual([101]);
    expect(mail.messages.map((m) => m.rowId)).toEqual([101, 103, 104]);
  });

  it("rejects a move to an unknown or unselectable folder before transport", async () => {
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    mail.selectedRows = [101, 102];
    await mail.moveSelected("a", "Missing");
    expect(move).not.toHaveBeenCalled();
    expect(across).not.toHaveBeenCalled();
    expect(mail.messages).toHaveLength(4);
    expect(toasts.error).toHaveBeenCalled();
  });

  it("removes only successful move groups and keeps failed selections", async () => {
    const move = vi.spyOn(api, "moveMessages").mockImplementation(async (_a, folder) => {
      if (folder === "Other") throw new Error("refused");
      return null;
    });
    mail.selectedRows = [101, 103];
    await mail.moveSelected("a", "Target");
    expect(move).toHaveBeenCalledWith("a", "INBOX", [1], "Target", 1);
    expect(move).toHaveBeenCalledWith("a", "Other", [2], "Target", 1);
    expect(mail.messages.map((m) => m.rowId)).toEqual([102, 103, 104]);
    expect(mail.selectedRows).toEqual([103]);
    expect(mail.total).toBe(3);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("refused"));
  });
});

describe("open the next message after removing the open one", () => {
  it("deleting the open message opens the one that took its place", async () => {
    const { mail } = await import("./store.svelte");
    const { api } = await import("./api");
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    mail.messages = [1, 2, 3].map((uid) => ({ uid, seen: true, flagged: false, subject: `m${uid}`, from: [], to: [], date: null, size: 0, hasAttachments: false } as never));
    mail.total = 3;
    mail.openUid = 2;
    (mail as unknown as { listValidity: number | null }).listValidity = 5;
    const open = vi.spyOn(mail, "open").mockImplementation(async (row) => { mail.openUid = row; });
    mail.folders = { ...mail.folders, a: [...(mail.folders.a ?? []), { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    await mail.deleteMessage(2);
    expect(open).toHaveBeenCalledExactlyOnceWith(3);
    expect(mail.messages.map((m) => m.uid)).toEqual([1, 3]);
  });

  it("deleting the last open message opens the previous one", async () => {
    const { mail } = await import("./store.svelte");
    const { api } = await import("./api");
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    mail.messages = [1, 2].map((uid) => ({ uid, seen: true, flagged: false, subject: `m${uid}`, from: [], to: [], date: null, size: 0, hasAttachments: false } as never));
    mail.total = 2;
    mail.openUid = 2;
    (mail as unknown as { listValidity: number | null }).listValidity = 5;
    const open = vi.spyOn(mail, "open").mockImplementation(async (row) => { mail.openUid = row; });
    mail.folders = { ...mail.folders, a: [...(mail.folders.a ?? []), { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    await mail.deleteMessage(2);
    expect(open).toHaveBeenCalledExactlyOnceWith(1);
  });
});

describe("quick filters and list keys", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    mail.messages = [
      { uid: 1, seen: false, flagged: false }, { uid: 2, seen: true, flagged: true },
      { uid: 3, seen: false, flagged: true, hasAttachments: true }, { uid: 4, seen: true, flagged: false },
    ].map((m) => ({ ...m, subject: "s", from: [], to: [], date: null, answered: false, size: 0 }) as never);
    mail.total = 4;
    mail.selectedRows = [];
    mail.selectionAnchor = null;
    mail.openUid = null;
    mail.quickFilter = "all";
  });

  it("filters the loaded list client-side without touching the loaded messages", () => {
    mail.setQuickFilter("unread");
    expect(mail.visibleMessages.map((m) => m.uid)).toEqual([1, 3]);
    mail.setQuickFilter("flagged");
    expect(mail.visibleMessages.map((m) => m.uid)).toEqual([2, 3]);
    mail.setQuickFilter("attachments");
    expect(mail.visibleMessages.map((m) => m.uid)).toEqual([3]);
    expect(mail.messages).toHaveLength(4);
    expect(mail.total).toBe(4);
  });

  it("keeps the open message visible under the unread filter", () => {
    mail.setQuickFilter("unread");
    mail.openUid = 4;
    expect(mail.visibleMessages.map((m) => m.uid)).toEqual([1, 3, 4]);
  });

  it("resets when changing folder or view and drops hidden selections when filtering", async () => {
    vi.spyOn(mail, "loadList").mockResolvedValue();
    mail.selectedRows = [1, 2];
    mail.setQuickFilter("unread");
    expect(mail.selectedRows).toEqual([1]);
    await mail.selectFolder("a", "Sent");
    expect(mail.quickFilter).toBe("all");
    mail.setQuickFilter("flagged");
    await mail.selectUnified();
    expect(mail.quickFilter).toBe("all");
  });

  it("selects all visible rows only, and clears the selection", () => {
    mail.setQuickFilter("flagged");
    mail.selectAllVisible();
    expect(mail.selectedRows).toEqual([2, 3]);
    mail.clearSelection();
    expect(mail.selectedRows).toEqual([]);
    expect(mail.selectionAnchor).toBeNull();
  });

  it("ranges and cursor movement use the visible rows", () => {
    mail.setQuickFilter("flagged");
    mail.selectRow(2, false, false);
    mail.selectRow(3, false, true);
    expect(mail.selectedRows).toEqual([2, 3]);
    mail.cursorUid = 2;
    mail.moveCursor(1);
    expect(mail.cursorUid).toBe(3);
  });

  it("applies bulk flag and delete to the given rows only", async () => {
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    const flag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    await mail.setRowsFlagged([1, 4], true);
    expect(flag).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1, 4], "flagged", true);
    expect(mail.messages.map((m) => m.flagged)).toEqual([true, true, true, true]);
    mail.folders = { ...mail.folders, a: [...(mail.folders.a ?? []), { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    mail.messages = mail.messages.map((m) => ({ ...m, uidValidity: 5 }));
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    await mail.deleteRows([1, 2]);
    expect(del).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1, 2], false, 5);
    expect(mail.messages.map((m) => m.uid)).toEqual([3, 4]);
    expect(mail.total).toBe(2);
  });

  it("marks only the given rows read or unread", async () => {
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    const flag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    mail.selectedRows = [1, 3];
    await mail.setSelectedSeen(true, [4]);
    expect(flag).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [4], "seen", true);
  });
});

describe("mark as read setting in open()", () => {
  const detail = { uid: 1, folder: "INBOX", subject: "s", from: [], to: [], cc: [], replyTo: [], date: null, messageId: null, references: [], html: "", text: "", attachments: [{ name: "a.txt" }], remoteImages: {} } as never;
  const seed = () => {
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    mail.folders = { a: [{ path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true }] };
    mail.messages = [1, 2].map((uid) => ({ uid, seen: false, flagged: false, subject: "s", from: [], to: [], date: null, answered: false, size: 0 }) as never);
    mail.openUid = null;
    mail.detail = null;
    (mail as unknown as { detailCache: Map<string, unknown> }).detailCache.clear();
    mail.quickFilter = "all";
  };
  let flag: ReturnType<typeof vi.spyOn>;
  beforeEach(() => {
    vi.restoreAllMocks();
    vi.useFakeTimers();
    seed();
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(api, "getMessage").mockImplementation(async (_a, _f, uid) => ({ ...(detail as object), uid }) as never);
    flag = vi.spyOn(api, "setFlag").mockResolvedValue(null) as never;
  });
  afterEach(() => { vi.useRealTimers(); mail.closeReader(); mail.reading = { mode: "open", seconds: 2 }; });

  it("marks read immediately when set to open (previous behaviour)", async () => {
    mail.reading = { mode: "open", seconds: 2 };
    await mail.open(1);
    expect(mail.messages[0].seen).toBe(true);
    expect(flag).not.toHaveBeenCalled();
  });

  it("marks read after N seconds and cancels when another message opens", async () => {
    mail.reading = { mode: "delay", seconds: 2 };
    await mail.open(1);
    expect(mail.messages[0].seen).toBe(false);
    expect(flag).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1], "seen", false); // undoes the server-side read of get_message
    await vi.advanceTimersByTimeAsync(1500);
    await mail.open(2);
    await vi.advanceTimersByTimeAsync(1999);
    expect(mail.messages[0].seen).toBe(false);
    expect(mail.messages[1].seen).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(mail.messages[1].seen).toBe(true);
    expect(mail.messages[0].seen).toBe(false);
    expect(flag).toHaveBeenLastCalledWith("a", "INBOX", [2], "seen", true);
  });

  it("does not mark read when the reader closes before the delay", async () => {
    mail.reading = { mode: "delay", seconds: 2 };
    await mail.open(1);
    mail.closeReader();
    await vi.advanceTimersByTimeAsync(5000);
    expect(mail.messages[0].seen).toBe(false);
    expect(flag).toHaveBeenCalledTimes(1);
  });

  it("never marks read when manual", async () => {
    mail.reading = { mode: "manual", seconds: 2 };
    await mail.open(1);
    await vi.advanceTimersByTimeAsync(60000);
    expect(mail.messages[0].seen).toBe(false);
    expect(flag).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1], "seen", false);
  });

  it("records that the opened message has attachments", async () => {

    await mail.open(1);
    expect((mail.messages[0] as { hasAttachments?: boolean }).hasAttachments).toBe(true);
  });

  it("persists reading changes through setReading", () => {
    mail.setReading({ mode: "delay", seconds: 500 });
    expect(mail.reading).toEqual({ mode: "delay", seconds: 60 });
  });
});

describe("drag from cached rows and across accounts", () => {
  const cachedRow = (uid: number): MessageSummary => ({ ...row("a", "INBOX", uid, uid), accountId: undefined, folder: undefined, rowId: undefined, cached: true, uidValidity: 5 });
  const liveRow = (uid: number): MessageSummary => ({ ...cachedRow(uid), cached: false, uidValidity: undefined });

  beforeEach(() => {
    vi.restoreAllMocks();
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    mail.selectedRows = [];
    mail.folders = {
      a: [{ path: "Target", name: "Target", delimiter: "/", role: null, selectable: true }],
      b: [{ path: "Other", name: "Other", delimiter: "/", role: null, selectable: true }],
    };
    mail.accounts = [{ id: "a", email: "a@x" }, { id: "b", email: "b@x" }] as never;
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
  });

  it("starts a drag on a cached row, refreshes, then moves the live row of the same generation", async () => {
    mail.messages = [cachedRow(7)];
    mail.total = 1;
    const refresh = vi.spyOn(mail, "loadList").mockImplementation(async () => {
      mail.messages = [liveRow(7)];
      (mail as unknown as { listValidity: number }).listValidity = 5;
    });
    const move = vi.spyOn(mail, "moveSelected").mockResolvedValue();
    mail.beginPointerMove(7, 1, 0, 0);
    expect(mail.updatePointerMove(1, 20, 0)).toBe(true);
    expect(mail.dragRows).toEqual([7]);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(refresh).toHaveBeenCalledOnce();
    expect(move).toHaveBeenCalledExactlyOnceWith("a", "Target", [7]);
  });

  it("never moves cached rows when the server cannot confirm them or the generation changed", async () => {
    const move = vi.spyOn(mail, "moveSelected").mockResolvedValue();
    mail.messages = [cachedRow(7)];
    vi.spyOn(mail, "loadList").mockResolvedValue(); // still display-only (offline)
    mail.beginPointerMove(7, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(move).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledTimes(1);

    mail.messages = [cachedRow(7)];
    vi.spyOn(mail, "loadList").mockImplementation(async () => {
      mail.messages = [liveRow(7)];
      (mail as unknown as { listValidity: number }).listValidity = 6;
    });
    mail.beginPointerMove(7, 2, 0, 0);
    mail.updatePointerMove(2, 20, 0);
    await mail.endPointerMove(2, { accountId: "a", folder: "Target" });
    expect(move).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledTimes(2);
  });

  it("dropping a unified row on another account's folder uses the cross-account move", async () => {
    mail.unified = true;
    mail.current = null;
    mail.messages = [{ ...row("a", "INBOX", 1, 101), uidValidity: 9 }];
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([{ uid: 1, status: "moved" } as never]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    const ok = vi.spyOn(toasts, "show").mockImplementation(() => 0);
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    mail.beginPointerMove(101, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.endPointerMove(1, { accountId: "b", folder: "Other" });
    expect(across).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1], 9, "b", "Other");
    expect(same).not.toHaveBeenCalled();
    expect(toasts.success).toHaveBeenCalled();
    ok.mockRestore();
  });

  it("highlights only valid folders and Escape (cancel) clears the drag and the highlight", () => {
    mail.messages = [liveRow(7)];
    mail.beginPointerMove(7, 1, 0, 0);
    mail.updateDragHover({ accountId: "a", folder: "Target" });
    expect(mail.dragHover).toBeNull(); // not dragging yet
    mail.updatePointerMove(1, 20, 0);
    mail.updateDragHover({ accountId: "a", folder: "Target" });
    expect(mail.dragHover).toEqual({ accountId: "a", folder: "Target" });
    mail.updateDragHover({ accountId: "a", folder: "Missing" });
    expect(mail.dragHover).toBeNull();
    mail.updateDragHover({ accountId: "b", folder: "Other" });
    mail.cancelPointerMove();
    expect(mail.dragRows).toEqual([]);
    expect(mail.dragHover).toBeNull();
  });

  it("a search that replaces the list before pointer-up cancels the drag: no move API is called", async () => {
    mail.messages = [liveRow(7)];
    (mail as unknown as { listValidity: number }).listValidity = 5;
    vi.spyOn(api, "searchMessages").mockResolvedValue({ messages: [{ ...liveRow(7), subject: "other message" }], total: 1, uidValidity: 5 } as never);
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove(7, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.search("hello");
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(across).not.toHaveBeenCalled();
    expect(same).not.toHaveBeenCalled();
  });

  it("a list replaced by another folder's rows with a reused UID is refused with a toast", async () => {
    mail.messages = [liveRow(7)];
    (mail as unknown as { listValidity: number }).listValidity = 5;
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove(7, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    // Replaced without going through a cancelling path: the drop still compares identities.
    mail.messages = [{ ...liveRow(7), accountId: "b", folder: "Other" }];
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(same).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledOnce();
  });

  it("same-account drag sends the verified UIDVALIDITY and shows the backend refusal", async () => {
    mail.messages = [liveRow(7)];
    (mail as unknown as { listValidity: number }).listValidity = 5;
    const same = vi.spyOn(api, "moveMessages").mockRejectedValue(new Error("The folder changed on the server; refresh the list and try again"));
    mail.folders = { ...mail.folders, a: [...mail.folders.a, { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true }] };
    mail.beginPointerMove(7, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(same).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [7], "Target", 5);
    expect(toasts.error).toHaveBeenCalledOnce();
    expect(String((toasts.error as unknown as { mock: { calls: string[][] } }).mock.calls[0][0])).toContain("The folder changed on the server");
    expect(mail.find(7)).toBeDefined();
  });

  it("does not highlight the source folder, and Escape before the threshold disarms the gesture", async () => {
    mail.messages = [liveRow(7)];
    (mail as unknown as { listValidity: number }).listValidity = 5;
    mail.folders = { ...mail.folders, a: [...mail.folders.a, { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true }] };
    mail.beginPointerMove(7, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    mail.updateDragHover({ accountId: "a", folder: "INBOX" });
    expect(mail.dragHover).toBeNull();
    mail.updateDragHover({ accountId: "a", folder: "Target" });
    expect(mail.dragHover).toEqual({ accountId: "a", folder: "Target" });
    mail.cancelPointerMove();

    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove(7, 2, 0, 0);
    expect(mail.pointerArmed).toBe(true);
    mail.cancelPointerMove(); // what Escape does
    expect(mail.pointerArmed).toBe(false);
    expect(mail.updatePointerMove(2, 40, 0)).toBe(false);
    await mail.endPointerMove(2, { accountId: "a", folder: "Target" });
    expect(same).not.toHaveBeenCalled();
  });


  it("menu moves without a known generation are refused and the list is refreshed", async () => {
    mail.messages = [{ ...liveRow(7), uidValidity: undefined }];
    (mail as unknown as { listValidity: number | null }).listValidity = null;
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    const refresh = vi.spyOn(mail, "loadList").mockResolvedValue();
    await mail.moveSelected("a", "Target", [7]);
    expect(same).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledOnce();
    expect(String((toasts.error as unknown as { mock: { calls: string[][] } }).mock.calls[0][0])).toContain("The folder list is out of date");
    expect(refresh).toHaveBeenCalledOnce();
    expect(mail.find(7)).toBeDefined();

    await mail.moveMessage(7, "Target");
    expect(same).not.toHaveBeenCalled();
    expect(refresh).toHaveBeenCalledTimes(2);
    expect(mail.find(7)).toBeDefined();
  });

  it("moving one message sends the listed generation", async () => {
    mail.messages = [liveRow(7)];
    (mail as unknown as { listValidity: number | null }).listValidity = 5;
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.moveMessage(7, "Target");
    expect(same).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [7], "Target", 5);
  });


  it("a unified row replaced by the same UID of another generation between pointer-down and threshold is never dragged or moved", async () => {
    mail.unified = true;
    mail.current = null;
    mail.folders = { ...mail.folders, a: [...mail.folders.a, { path: "Archive", name: "Archive", delimiter: "/", role: "archive", selectable: true }] };
    mail.messages = [{ ...row("a", "INBOX", 7, 101), uidValidity: 5 }];
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove(101, 1, 0, 0);
    // A refresh swaps in UID 7 of generation 6 under the same row id.
    mail.messages = [{ ...row("a", "INBOX", 7, 101), uidValidity: 6 }];
    expect(mail.updatePointerMove(1, 20, 0)).toBe(false);
    expect(mail.dragRows).toEqual([]);
    mail.updateDragHover({ accountId: "a", folder: "Archive" });
    expect(mail.dragHover).toBeNull();
    await mail.endPointerMove(1, { accountId: "a", folder: "Archive" });
    expect(across).not.toHaveBeenCalled();
    expect(same).not.toHaveBeenCalled();
  });

  it("a whole selection is snapshotted at pointer-down: one replaced row cancels the drag", async () => {
    mail.unified = true;
    mail.current = null;
    mail.messages = [{ ...row("a", "INBOX", 7, 101), uidValidity: 5 }, { ...row("a", "INBOX", 8, 102), uidValidity: 5 }];
    mail.selectedRows = [101, 102];
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove(101, 1, 0, 0);
    mail.messages = [{ ...row("a", "INBOX", 7, 101), uidValidity: 5 }, { ...row("a", "INBOX", 8, 102), uidValidity: 6 }];
    expect(mail.updatePointerMove(1, 20, 0)).toBe(false);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(same).not.toHaveBeenCalled();
  });

  it("a refresh that changes a snapshotted row's generation cancels an armed gesture", async () => {
    mail.unified = true;
    mail.current = null;
    mail.messages = [{ ...row("a", "INBOX", 7, 101), uidValidity: 5 }];
    vi.spyOn(api, "listUnifiedInbox").mockResolvedValue({ messages: [{ ...row("a", "INBOX", 7, 0), rowId: undefined, uidValidity: 6 }], total: 1, cursor: null, failures: [] } as never);
    mail.beginPointerMove(101, 1, 0, 0);
    expect(mail.pointerArmed).toBe(true);
    await mail.loadList();
    expect(mail.pointerArmed).toBe(false);
    expect(mail.updatePointerMove(1, 20, 0)).toBe(false);
  });


  const archiveFolders = () => {
    mail.folders = { ...mail.folders, a: [...mail.folders.a, { path: "Archive", name: "Archive", delimiter: "/", role: "archive", selectable: true }] };
  };

  it("rejects a drag whose rows come from one folder under two generations: nothing moves, the list refreshes", async () => {
    mail.unified = true;
    mail.current = null;
    archiveFolders();
    mail.messages = [{ ...row("a", "INBOX", 7, 101), uidValidity: 5 }, { ...row("a", "INBOX", 8, 102), uidValidity: 6 }];
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    const refresh = vi.spyOn(mail, "loadList").mockResolvedValue();
    mail.selectedRows = [102, 101];
    mail.beginPointerMove(102, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.endPointerMove(1, { accountId: "a", folder: "Archive" });
    expect(across).not.toHaveBeenCalled();
    expect(same).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledWith("The list changed; refresh and try again.");
    expect(refresh).toHaveBeenCalledOnce();

    // The Move menu path is refused the same way.
    await mail.moveSelected("a", "Archive", [102, 101]);
    expect(same).not.toHaveBeenCalled();
    expect(refresh).toHaveBeenCalledTimes(2);
  });

  it("load more with a newer generation of a shown folder reloads instead of keeping stale rows next to new ones", async () => {
    mail.unified = true;
    mail.current = null;
    archiveFolders();
    mail.messages = [{ ...row("a", "INBOX", 7, 0), rowId: undefined, uidValidity: 5 }].map((m) => ({ ...m }));
    mail.messages = mail.messages.map((m) => ({ ...m, rowId: 101 }));
    (mail as unknown as { unifiedCursor: Record<string, number> }).unifiedCursor = { a: 1 };
    const page = (...ms: MessageSummary[]) => ({ messages: ms, total: ms.length, cursor: null, failures: [] }) as never;
    const gen6 = (uid: number) => ({ ...row("a", "INBOX", uid, 0), rowId: undefined, uidValidity: 6 });
    const list = vi.spyOn(api, "listUnifiedInbox").mockResolvedValueOnce(page(gen6(8))).mockResolvedValue(page(gen6(8), gen6(7)));
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.loadMore();
    expect(list).toHaveBeenCalledTimes(2);
    // Every visible row of that folder now has the new generation; the stale UID 7 gen 5 is gone.
    expect(mail.messages.map((m) => [m.uid, m.uidValidity])).toEqual([[8, 6], [7, 6]]);
    expect(across).not.toHaveBeenCalled();
    expect(same).not.toHaveBeenCalled();
  });


  it("a generation-changing reload of the unified list clears selection, cursor and reader; Move then reaches no message", async () => {
    mail.accounts = [{ id: "a", email: "a@x" }] as never;
    archiveFolders();
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    const unified = (validity: number) => ({
      messages: [{ ...row("a", "INBOX", 7, 0), rowId: undefined, uidValidity: validity }],
      total: 1, cursor: null, failures: [],
    }) as never;
    const list = vi.spyOn(api, "listUnifiedInbox").mockResolvedValue(unified(5));
    await mail.selectUnified("all");
    const first = mail.messages[0];
    const firstRow = mail.rowId(first);
    mail.selectedRows = [firstRow];
    mail.cursorUid = firstRow;
    mail.openUid = firstRow;

    list.mockResolvedValue(unified(6)); // the folder was recreated: UID 7 is another message
    await mail.loadList();
    expect(mail.rowId(mail.messages[0])).not.toBe(firstRow);
    expect(mail.selectedRows).toEqual([]);
    expect(mail.cursorUid).toBeNull();
    expect(mail.openUid).toBeNull();

    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.moveSelected("a", "Archive");
    expect(same).not.toHaveBeenCalled();
    expect(across).not.toHaveBeenCalled();
  });


  it("a folder-search refresh cannot move a replacement through the old reader", async () => {
    const page = (uidValidity: number, subject: string) => ({
      messages: [{ ...liveRow(7), subject }], total: 1, uidValidity,
    });
    vi.spyOn(api, "searchMessages")
      .mockResolvedValueOnce(page(5, "old message") as never)
      .mockResolvedValueOnce(page(6, "replacement") as never);
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.search("message");
    mail.selectedRows = [7];
    mail.cursorUid = 7;
    mail.openUid = 7;
    await mail.refresh();
    if (mail.openUid !== null) await mail.moveMessage(mail.openUid, "Target");
    expect(move).not.toHaveBeenCalled();
    expect(mail.openUid).toBeNull();
    expect(mail.cursorUid).toBeNull();
    expect(mail.selectedRows).toEqual([]);
  });


  it("cannot move a replacement after an unbound search page and clearSearch", async () => {
    const page = (subject: string, uidValidity?: number) => ({
      messages: [{ ...liveRow(7), subject }], total: 1, uidValidity,
    });
    vi.spyOn(api, "searchMessages")
      .mockResolvedValueOnce(page("old message", 5) as never)
      .mockResolvedValueOnce(page("unbound result") as never);
    vi.spyOn(api, "listMessages")
      .mockResolvedValueOnce(page("replacement", 6) as never);
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.search("message");
    mail.openUid = 7;
    await mail.refresh();
    await mail.clearSearch();
    if (mail.openUid !== null) await mail.moveMessage(mail.openUid, "Target");
    expect(move).not.toHaveBeenCalled();
    expect(mail.openUid).toBeNull();
  });


  it("does not offer Reader Move on a replacement while displaying the old body", async () => {
    const uid = 7021;
    const page = (uidValidity: number, subject: string) => ({
      uidValidity, total: 1, messages: [{ ...liveRow(uid), seen: true, subject }],
    }) as never;
    const body = (subject: string) => ({
      uid, subject, from: [], to: [], cc: [], replyTo: [], attachments: [],
    }) as never;
    vi.spyOn(api, "listMessages")
      .mockResolvedValueOnce(page(5, "old"))
      .mockResolvedValueOnce(page(6, "replacement"));
    vi.spyOn(api, "getMessage")
      .mockResolvedValueOnce(body("old"))
      .mockResolvedValueOnce(body("replacement"));
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.loadList();
    await mail.open(uid);
    expect(mail.detail?.subject).toBe("old");
    await mail.loadList();
    expect(mail.openUid).toBeNull();
    await mail.open(uid);
    if (mail.detail?.subject === "old" && mail.openUid !== null) {
      await mail.moveMessage(mail.openUid, "Target");
    }
    expect(move).not.toHaveBeenCalled();
    expect(mail.detail?.subject).toBe("replacement");
  });

  it("folder pagination of another generation reloads instead of appending", async () => {
    const msg = (uid: number) => ({ ...liveRow(uid), uidValidity: undefined });
    const list = vi.spyOn(api, "listMessages")
      .mockResolvedValueOnce({ uidValidity: 5, total: 60, messages: [msg(2)] } as never)
      .mockResolvedValueOnce({ uidValidity: 6, total: 2, messages: [msg(9)] } as never) // page 1: other generation
      .mockResolvedValueOnce({ uidValidity: 6, total: 2, messages: [msg(8), msg(7)] } as never); // the reload
    await mail.loadList();
    mail.selectedRows = [2];
    await mail.loadMore();
    expect(list).toHaveBeenCalledTimes(3);
    expect(mail.messages.map((m) => m.uid)).toEqual([8, 7]);
    expect(mail.selectedRows).toEqual([]);
    expect(mail.loadedValidity).toBe(6);
  });


  describe("unified reader against a folder that advanced its generation", () => {
    const stale = "Mail server error: The folder changed on the server; refresh the list and try again";
    const unifiedPage = (validity: number) => ({
      messages: [{ ...row("a", "INBOX", 7, 0), rowId: undefined, seen: true, uidValidity: validity }],
      total: 1, cursor: null, failures: [],
    }) as never;
    const setup = async () => {
      (mail as unknown as { detailCache: Map<string, unknown> }).detailCache.clear();
      mail.closeReader();
      mail.accounts = [{ id: "a", email: "a@x" }] as never;
      vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
      vi.spyOn(api, "folderStatus").mockResolvedValue([]);
      const list = vi.spyOn(api, "listUnifiedInbox").mockResolvedValue(unifiedPage(5));
      await mail.selectUnified("all");
      vi.spyOn(toasts, "error").mockImplementation(() => 0);
      return list;
    };

    it("open sends the row's generation, shows no body when refused, refreshes and closes the reader", async () => {
      const list = await setup();
      const get = vi.spyOn(api, "getMessage").mockImplementation(async (_a, _f, _u, _img, expected) => {
        if (expected === 5) throw stale; // the backend has advanced to 6
        return { uid: 7, subject: "new", from: [], to: [], cc: [], replyTo: [], attachments: [] } as never;
      });
      list.mockResolvedValue(unifiedPage(6));
      await mail.open(mail.rowId(mail.messages[0]));
      expect(get).toHaveBeenCalledExactlyOnceWith("a", "INBOX", 7, false, 5);
      expect(mail.detail).toBeNull();
      expect(mail.openUid).toBeNull();
      expect(toasts.error).toHaveBeenCalledWith("The message changed on the server; the list was refreshed.");
      await vi.waitFor(() => expect(mail.messages[0].uidValidity).toBe(6));
    });

    it("showRemoteImages sends the generation and a refusal refreshes without showing a body", async () => {
      const list = await setup();
      const get = vi.spyOn(api, "getMessage").mockResolvedValueOnce({ uid: 7, subject: "old", from: [], to: [], cc: [], replyTo: [], attachments: [], remoteImages: "blocked" } as never);
      await mail.open(mail.rowId(mail.messages[0]));
      expect(mail.detail?.subject).toBe("old");
      get.mockRejectedValueOnce(stale);
      list.mockResolvedValue(unifiedPage(6));
      await mail.showRemoteImages();
      expect(get).toHaveBeenLastCalledWith("a", "INBOX", 7, true, 5);
      expect(mail.detail).toBeNull();
      expect(mail.openUid).toBeNull();
      await vi.waitFor(() => expect(mail.messages[0].uidValidity).toBe(6));
    });

    it("a showRemoteImages response for a row that changed generation meanwhile is neither shown nor cached", async () => {
      const list = await setup();
      const get = vi.spyOn(api, "getMessage").mockResolvedValueOnce({ uid: 7, subject: "old", from: [], to: [], cc: [], replyTo: [], attachments: [] } as never);
      await mail.open(mail.rowId(mail.messages[0]));
      let release!: (v: never) => void;
      get.mockImplementationOnce(() => new Promise((r) => { release = r as never; }));
      expect(mail.detail?.subject).toBe("old");
      const pending = mail.showRemoteImages();
      list.mockResolvedValue(unifiedPage(6));
      await mail.loadList();
      release({ uid: 7, subject: "late old", from: [], to: [], cc: [], replyTo: [], attachments: [] } as never);
      await pending;
      expect(mail.detail?.subject).not.toBe("late old");
    });
  });

});
