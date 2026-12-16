import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { indexMap, selectRow } from "./selection";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { refKey, refOf } from "./types";
import { select, cachedRow, detailOf, keysOf, live, raw, ref, refOfRow, resetStore, rowKey, typedError, uidOfRow } from "./test-support";


const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string, es: string) => locale.value === "en" ? en : es,
  currentLocale: () => locale.value,
}));

const offline = () => typedError("network", "offline");
const OFFLINE_EN = "Could not reach the server. Check your connection.";

describe("message selection", () => {
  const rows = ["r10", "r20", "r30", "r40"];
  const set = (...ids: string[]) => new Set(ids);
  it("replaces the selection on an ordinary click", () => {
    expect(selectRow(rows, set("r10", "r20"), "r10", "r30", false, false)).toEqual({ selected: set("r30"), anchor: "r30" });
  });
  it("toggles rows without changing the others", () => {
    expect(selectRow(rows, set("r10"), "r10", "r30", true, false)).toEqual({ selected: set("r10", "r30"), anchor: "r30" });
    expect(selectRow(rows, set("r10", "r30"), "r30", "r10", true, false)).toEqual({ selected: set("r30"), anchor: "r10" });
  });
  it("selects an inclusive range in either direction", () => {
    expect([...selectRow(rows, set("r20"), "r20", "r40", false, true).selected]).toEqual(["r20", "r30", "r40"]);
    expect(selectRow(rows, set("r40"), "r40", "r20", false, true).anchor).toBe("r40");
    expect([...selectRow(rows, set("r40"), "r40", "r20", false, true).selected]).toEqual(["r20", "r30", "r40"]);
  });
  it("does not select nonexistent rows and recovers from a missing anchor", () => {
    expect(selectRow(rows, set("r10"), "r10", "r99", false, false)).toEqual({ selected: set("r10"), anchor: "r10" });
    expect(selectRow(rows, set(), "r99", "r20", false, true)).toEqual({ selected: set("r20"), anchor: "r20" });
  });
  it("takes positions from an index map built once, not by searching the rows", () => {
    const index = indexMap(rows);
    expect(index.get("r30")).toBe(2);
    expect([...selectRow(rows, set(), "r10", "r30", false, true, index).selected]).toEqual(["r10", "r20", "r30"]);
  });
});

describe("shared selection actions", () => {
  let k1: string, k2: string, k3: string, k4: string;
  const r1 = ref("a", "INBOX", 1);
  const r2 = ref("b", "INBOX", 1);
  const r3 = ref("a", "Other", 2);
  const r4 = ref("a", "INBOX", 3);

  beforeEach(() => {
    vi.restoreAllMocks();
    locale.value = "en";
    resetStore(mail);
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [live("a", "INBOX", 1), live("b", "INBOX", 1), live("a", "Other", 2), live("a", "INBOX", 3)];
    [k1, k2, k3, k4] = keysOf(mail.list.messages);
    mail.list.total = 4;
    mail.accounts.folders = { a: [{ path: "Target", name: "Target", delimiter: "/", role: null, selectable: true }] };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
  });

  it("gives every ingested row the id of its ref, so the same message always has the same id", () => {
    expect(mail.list.messages.map((m) => (m.state === "live" ? m.ref : null))).toEqual([r1, r2, r3, r4]);
    expect(rowKey(live("a", "INBOX", 1))).toBe(k1);
    expect(rowKey(live("a", "INBOX", 1, 2))).not.toBe(k1); // another generation is another message
    expect(mail.list.messages[0].id).toBe(k1);
  });

  it("reports notification failures in Spanish and restores the setting", async () => {
    locale.value = "es-419";
    mail.prefs.notificationsEnabled = true;
    vi.spyOn(api, "setNotificationsEnabled").mockRejectedValue(offline());
    await mail.setNotifications(false);
    expect(mail.prefs.notificationsEnabled).toBe(true);
    expect(toasts.error).toHaveBeenCalledWith("No se pudieron cambiar las notificaciones: No se pudo conectar con el servidor. Revisa tu conexión.");
  });

  it("reports sound failures in Spanish and restores the setting", async () => {
    locale.value = "es-419";
    mail.prefs.notificationSound = true;
    vi.spyOn(api, "setNotificationSound").mockRejectedValue(offline());
    await mail.setNotificationSound(false);
    expect(mail.prefs.notificationSound).toBe(true);
    expect(toasts.error).toHaveBeenCalledWith("No se pudo cambiar el sonido de las notificaciones: No se pudo conectar con el servidor. Revisa tu conexión.");
  });

  it("saves the sound setting and defaults to on", async () => {
    locale.value = "en";
    expect(mail.prefs.notificationSound).toBe(true);
    const save = vi.spyOn(api, "setNotificationSound").mockResolvedValue(null);
    await mail.setNotificationSound(false);
    expect(save).toHaveBeenCalledWith(false);
    expect(mail.prefs.notificationSound).toBe(false);
    expect(toasts.error).not.toHaveBeenCalled();
    mail.prefs.notificationSound = true;
  });

  it("distinguishes clicks and drags and clears cancelled pointers", async () => {
    const move = vi.spyOn(mail, "moveSelected").mockResolvedValue();
    mail.beginPointerMove(k1, 1, 0, 0);
    expect(mail.updatePointerMove(1, 8, 0)).toBe(false);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(move).not.toHaveBeenCalled();
    mail.beginPointerMove(k1, 2, 0, 0);
    expect(mail.updatePointerMove(2, 20, 0)).toBe(true);
    expect(mail.ui.dragRows).toEqual([k1]);
    mail.cancelPointerMove(2);
    expect(mail.ui.dragRows).toEqual([]);
    await mail.endPointerMove(2, { accountId: "a", folder: "Target" });
    expect(move).not.toHaveBeenCalled();
  });

  it("only moves a drag to a selectable folder of a known account", async () => {
    const move = vi.spyOn(mail, "moveSelected").mockResolvedValue();
    mail.accounts.folders = { ...mail.accounts.folders, b: [{ path: "NoSelect", name: "NoSelect", delimiter: "/", role: null, selectable: false }] };
    for (const target of [null, { accountId: "b", folder: "NoSelect" }, { accountId: "c", folder: "Target" }, { accountId: "a", folder: "Missing" }]) {
      mail.beginPointerMove(k1, 1, 0, 0);
      mail.updatePointerMove(1, 20, 0);
      await mail.endPointerMove(1, target);
    }
    expect(move).not.toHaveBeenCalled();
    select(mail, [k1, k2]);
    mail.beginPointerMove(k1, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(move).toHaveBeenCalledExactlyOnceWith("a", "Target", [k1, k2]);
    move.mockClear();
    select(mail, [k1]);
    mail.beginPointerMove(k1, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(move).toHaveBeenCalledExactlyOnceWith("a", "Target", [k1]);
    expect(mail.ui.dragRows).toEqual([]);
  });

  it("ordinary click opens the row without starting a multi-selection", () => {
    const open = vi.spyOn(mail, "open").mockImplementation(async (row) => { mail.reader.openKey = row; });
    mail.clickRow(k1, false, false);
    expect([...mail.selection.selected]).toEqual([]);
    expect(open).toHaveBeenCalledExactlyOnceWith(k1);
    mail.clickRow(k2, true, false);
    expect([...mail.selection.selected]).toEqual([k1, k2]);
    expect(open).toHaveBeenCalledTimes(1);
    mail.clickRow(k4, false, true);
    expect([...mail.selection.selected]).toEqual([k2, k3, k4]);
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("marks grouped identities, reports failures and leaves unrelated rows unchanged", async () => {
    const flag = vi.spyOn(api, "setFlag").mockImplementation(async (refs) => {
      if (refs[0].accountId === "b") throw offline();
      return null;
    });
    select(mail, [k1, k2, k3]);
    await mail.setSeen([...mail.selection.selected], true);
    expect(flag).toHaveBeenCalledWith([r1], "seen", true);
    expect(flag).toHaveBeenCalledWith([r2], "seen", true);
    expect(flag).toHaveBeenCalledWith([r3], "seen", true);
    expect(mail.list.messages.map((m) => m.seen)).toEqual([true, false, true, false]);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining(OFFLINE_EN));
    await mail.setSeen([...mail.selection.selected], false);
    expect(flag).toHaveBeenCalledWith([r1], "seen", false);
  });

  it.each(["archive", "junk"] as const)("moves selected same-UID messages to each account's advertised %s folder", async (role) => {
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    mail.accounts.folders = {
      a: [{ path: "A special", name: "A", delimiter: null, role, selectable: true }],
      b: [{ path: "B special", name: "B", delimiter: null, role, selectable: true }],
    };
    select(mail, [k1, k2]);
    await mail.moveToSpecial(role);
    expect(move).toHaveBeenCalledTimes(2);
    expect(move).toHaveBeenCalledWith([r1], "A special");
    expect(move).toHaveBeenCalledWith([r2], "B special");
    expect(keysOf(mail.list.messages)).toEqual([k3, k4]);
    expect([...mail.selection.selected]).toEqual([]);
    expect(mail.list.total).toBe(2);
  });

  it.each(["archive", "junk"] as const)("reports a missing %s folder without moving or changing that account's messages", async (role) => {
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    mail.accounts.folders = {
      a: [{ path: "A special", name: "A", delimiter: null, role, selectable: true }],
      b: [{ path: "named like a target", name: "Archive", delimiter: null, role: null, selectable: true }],
    };
    const ask = vi.spyOn(mail, "askForRole").mockResolvedValue(false);
    select(mail, [k1, k2]);
    await mail.moveToSpecial(role);
    // The user is asked which folder it is; cancelling leaves that account's mail untouched.
    expect(ask).toHaveBeenCalledExactlyOnceWith("b", role);
    expect(move).toHaveBeenCalledExactlyOnceWith([r1], "A special");
    expect(keysOf(mail.list.messages)).toEqual([k2, k3, k4]);
    expect([...mail.selection.selected]).toEqual([k2]);
    expect(mail.list.total).toBe(3);
  });

  it("reports folder discovery failure distinctly without moving or changing the selection", async () => {
    vi.spyOn(api, "listFolders").mockRejectedValue(offline());
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    select(mail, [k2]);
    await mail.moveToSpecial("archive");
    expect(move).not.toHaveBeenCalled();
    expect(keysOf(mail.list.messages)).toEqual([k1, k2, k3, k4]);
    expect([...mail.selection.selected]).toEqual([k2]);
    expect(mail.list.total).toBe(4);
    expect(toasts.error).toHaveBeenCalledWith(`Could not load folders for account b: ${OFFLINE_EN} Retry loading folders.`);
  });

  it("reports folder discovery failure in Spanish without changing selection", async () => {
    locale.value = "es-419";
    vi.spyOn(api, "listFolders").mockRejectedValue(offline());
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    select(mail, [k2]);
    await mail.moveToSpecial("archive");
    expect(move).not.toHaveBeenCalled();
    expect([...mail.selection.selected]).toEqual([k2]);
    expect(toasts.error).toHaveBeenCalledWith("No se pudieron cargar las carpetas de la cuenta b: No se pudo conectar con el servidor. Revisa tu conexión. Intenta cargar las carpetas nuevamente.");
  });

  it.each([false, true])("cancels deferred discovery after navigation (return to original: %s)", async (returnToOriginal) => {
    let resolve!: (folders: Awaited<ReturnType<typeof api.listFolders>>) => void;
    vi.spyOn(api, "listFolders").mockReturnValue(new Promise((done) => { resolve = done; }));
    vi.spyOn(mail, "loadList").mockResolvedValue();
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    select(mail, [k2]);
    const pending = mail.moveToSpecial("archive");
    await mail.selectFolder("b", "Other");
    if (returnToOriginal) await mail.selectUnified();
    mail.list.messages = [live("b", "INBOX", 1)];
    select(mail, [k2]);
    mail.list.total = 1;
    resolve([{ path: "Archive", name: "Archive", delimiter: null, role: "archive", selectable: true }]);
    await pending;
    expect(move).not.toHaveBeenCalled();
    expect(keysOf(mail.list.messages)).toEqual([k2]);
    expect([...mail.selection.selected]).toEqual([k2]);
    expect(mail.list.total).toBe(1);
    expect(toasts.error).not.toHaveBeenCalled();
  });

  it("loads an uncached account's folders and uses only selectable advertised roles", async () => {
    const list = vi.spyOn(api, "listFolders").mockResolvedValue([
      { path: "Hidden", name: "Hidden", delimiter: null, role: "junk", selectable: false },
      { path: "Spam", name: "Spam", delimiter: null, role: "junk", selectable: true },
    ]);
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    select(mail, [k2]);
    await mail.moveToSpecial("junk");
    expect(list).toHaveBeenCalledExactlyOnceWith("b");
    expect(move).toHaveBeenCalledExactlyOnceWith([r2], "Spam");
  });

  it("moves only the opened row when one is explicitly supplied", async () => {
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    mail.accounts.folders = { b: [{ path: "B archive", name: "B", delimiter: null, role: "archive", selectable: true }] };
    select(mail, [k1, k2]);
    await mail.moveToSpecial("archive", [k2]);
    expect(move).toHaveBeenCalledExactlyOnceWith([r2], "B archive");
    expect([...mail.selection.selected]).toEqual([k1]);
    expect(keysOf(mail.list.messages)).toEqual([k1, k3, k4]);
  });

  it("rejects a move to an unknown or unselectable folder before transport", async () => {
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    select(mail, [k1, k2]);
    await mail.moveSelected("a", "Missing");
    expect(move).not.toHaveBeenCalled();
    expect(across).not.toHaveBeenCalled();
    expect(mail.list.messages).toHaveLength(4);
    expect(toasts.error).toHaveBeenCalled();
  });

  it("removes only successful move groups and keeps failed selections", async () => {
    const move = vi.spyOn(api, "moveMessages").mockImplementation(async (refs) => {
      if (refs[0].folder === "Other") throw typedError("refused");
      return null;
    });
    select(mail, [k1, k3]);
    await mail.moveSelected("a", "Target");
    expect(move).toHaveBeenCalledWith([r1], "Target");
    expect(move).toHaveBeenCalledWith([r3], "Target");
    expect(keysOf(mail.list.messages)).toEqual([k2, k3, k4]);
    expect([...mail.selection.selected]).toEqual([k3]);
    expect(mail.list.total).toBe(3);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("The server refused the request."));
  });
});

describe("open the next message after removing the open one", () => {
  const seed = (uids: number[], openUid: number) => {
    resetStore(mail);
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = uids.map((uid) => live("a", "INBOX", uid, 5, { seen: true }));
    mail.list.total = uids.length;
    const open = mail.list.messages.find((m) => uidOfRow(m) === openUid)!;
    mail.reader.openKey = rowKey(open);
    mail.reader.openRef = refOfRow(open);
    mail.accounts.folders = { a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    return keysOf(mail.list.messages);
  };

  it("deleting the open message opens the one that took its place", async () => {
    const [, k2, k3] = seed([1, 2, 3], 2);
    const open = vi.spyOn(mail, "open").mockImplementation(async (row) => { mail.reader.openKey = row; });
    vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    await mail.deleteRows([k2]);
    expect(open).toHaveBeenCalledExactlyOnceWith(k3);
    expect(mail.list.messages.map((m) => uidOfRow(m))).toEqual([1, 3]);
  });

  it("deleting the last open message opens the previous one", async () => {
    const [k1, k2] = seed([1, 2], 2);
    const open = vi.spyOn(mail, "open").mockImplementation(async (row) => { mail.reader.openKey = row; });
    vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    await mail.deleteRows([k2]);
    expect(open).toHaveBeenCalledExactlyOnceWith(k1);
  });
});

describe("quick filters and list keys", () => {
  let keys: string[];
  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = [
      live("a", "INBOX", 1, 5, { seen: false, flagged: false }), live("a", "INBOX", 2, 5, { seen: true, flagged: true }),
      live("a", "INBOX", 3, 5, { seen: false, flagged: true, hasAttachments: true }), live("a", "INBOX", 4, 5, { seen: true, flagged: false }),
    ];
    keys = keysOf(mail.list.messages);
    mail.list.total = 4;
  });

  it("filters the loaded list client-side without touching the loaded messages", () => {
    mail.setQuickFilter("unread");
    expect(mail.selection.visibleMessages.map((m) => uidOfRow(m))).toEqual([1, 3]);
    mail.setQuickFilter("flagged");
    expect(mail.selection.visibleMessages.map((m) => uidOfRow(m))).toEqual([2, 3]);
    mail.setQuickFilter("attachments");
    expect(mail.selection.visibleMessages.map((m) => uidOfRow(m))).toEqual([3]);
    expect(mail.list.messages).toHaveLength(4);
    expect(mail.list.total).toBe(4);
  });

  it("filters unified rows across accounts for unread, flagged, and attachments", () => {
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [
      live("a", "INBOX", 10, 5, { seen: false, flagged: false, hasAttachments: true }),
      live("b", "INBOX", 20, 7, { seen: true, flagged: true, hasAttachments: false }),
      live("b", "INBOX", 21, 7, { seen: true, flagged: false, hasAttachments: true }),
    ];
    mail.setQuickFilter("attachments");
    expect(mail.selection.visibleMessages.map((m) => uidOfRow(m))).toEqual([10, 21]);
    mail.setQuickFilter("unread");
    expect(mail.selection.visibleMessages.map((m) => uidOfRow(m))).toEqual([10]);
    mail.setQuickFilter("flagged");
    expect(mail.selection.visibleMessages.map((m) => uidOfRow(m))).toEqual([20]);
  });

  it("hides an open non-matching message and closes the reader when switching to unread, flagged, or attachments (owner's case)", async () => {
    // Only the open read, unflagged, attachment-free message is loaded.
    const onlyRead = live("a", "INBOX", 4, 5, { seen: true, flagged: false, hasAttachments: false });
    mail.list.replace([onlyRead]);
    mail.list.total = 1;
    vi.spyOn(api, "getMessage").mockResolvedValue(detailOf(ref("a", "INBOX", 4, 5)));

    await mail.open(onlyRead.id);
    expect(mail.reader.openKey).toBe(onlyRead.id);

    for (const chip of ["unread", "flagged", "attachments"] as const) {
      await mail.open(onlyRead.id);
      mail.setQuickFilter(chip);
      expect(mail.selection.visibleMessages).toEqual([]);
      expect(mail.reader.openKey).toBeNull();
      expect(mail.selection.keptOpenKey).toBeNull();
      mail.setQuickFilter("all");
    }
  });

  it("keeps an unread message open and visible under 'unread' after it becomes read until another row is opened or the chip changes", async () => {
    const unread1 = keys[0];
    const unread2 = keys[2];
    vi.spyOn(api, "getMessage").mockImplementation(async (r) => detailOf(r));
    vi.spyOn(api, "setFlag").mockResolvedValue(null);
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();

    mail.setQuickFilter("unread");
    await mail.open(unread1);
    expect(mail.list.find(unread1)?.seen).toBe(true);
    expect(mail.selection.keptOpenKey).toBe(unread1);
    expect(mail.selection.visibleMessages.map((m) => uidOfRow(m))).toEqual([1, 3]);

    // Opening another unread row drops the previously kept-open read row from the unread list.
    await mail.open(unread2);
    expect(mail.selection.keptOpenKey).toBe(unread2);
    expect(mail.selection.visibleMessages.map((m) => uidOfRow(m))).toEqual([3]);

    // Switching to a chip the open row no longer matches hides it and closes the reader.
    mail.setQuickFilter("unread");
    expect(mail.reader.openKey).toBeNull();
    expect(mail.selection.visibleMessages).toEqual([]);
  });

  it("keeps the open row and reader when switching to a chip it matches", async () => {
    vi.spyOn(api, "getMessage").mockResolvedValue(detailOf(ref("a", "INBOX", 2, 5)));
    await mail.open(keys[1]); // read, flagged
    expect(mail.reader.openKey).toBe(keys[1]);

    mail.setQuickFilter("flagged");
    expect(mail.reader.openKey).toBe(keys[1]);
    expect(mail.selection.keptOpenKey).toBe(keys[1]);
    expect(mail.selection.visibleMessages.map((m) => uidOfRow(m))).toEqual([2, 3]);
  });

  it("keeps the reader and row when an inline reply is open and switching to a non-matching chip", async () => {
    vi.spyOn(api, "getMessage").mockResolvedValue(detailOf(ref("a", "INBOX", 4, 5)));
    await mail.open(keys[3]); // read, unflagged
    mail.composer.openInline({
      accountId: "a",
      mode: "reply",
      to: "x@example.test",
      cc: "",
      bcc: "",
      subject: "Re: s",
      quote: "",
      inReplyTo: null,
      references: [],
      forward: null,
      source: ref("a", "INBOX", 4, 5),
    });

    mail.setQuickFilter("unread");
    expect(mail.reader.openKey).toBe(keys[3]);
    expect(mail.selection.keptOpenKey).toBe(keys[3]);
    expect(mail.selection.visibleMessages.map((m) => uidOfRow(m))).toEqual([1, 3, 4]);
  });

  it("clears keptOpenKey on list replace that drops the row and on search", async () => {
    vi.spyOn(api, "getMessage").mockResolvedValue(detailOf(ref("a", "INBOX", 1, 5)));
    vi.spyOn(api, "setFlag").mockResolvedValue(null);
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    mail.setQuickFilter("unread");
    await mail.open(keys[0]);
    expect(mail.selection.keptOpenKey).toBe(keys[0]);

    // List replacement dropping the row clears keptOpenKey.
    mail.list.replace([live("a", "INBOX", 3, 5, { seen: false })]);
    // Use replaceRows via search to exercise list reconciliation.
    vi.spyOn(api, "searchMessages").mockResolvedValue({
      folder: "INBOX",
      page: 0,
      pageSize: 30,
      uidValidity: 5,
      total: 1,
      messages: [raw(1, { seen: true })],
      matches: 1,
      complete: true,
    });
    mail.list.current = { accountId: "a", folder: "INBOX" };
    await mail.search("test");
    expect(mail.selection.keptOpenKey).toBeNull();
  });

  it("resets when changing folder or view and drops hidden selections when filtering", async () => {
    vi.spyOn(mail, "loadList").mockResolvedValue();
    select(mail, [keys[0], keys[1]]);
    mail.setQuickFilter("unread");
    expect([...mail.selection.selected]).toEqual([keys[0]]);
    await mail.selectFolder("a", "Sent");
    expect(mail.selection.quickFilter).toBe("all");
    mail.setQuickFilter("flagged");
    await mail.selectUnified();
    expect(mail.selection.quickFilter).toBe("all");
  });

  it("selects all visible rows only, and clears the selection", () => {
    mail.setQuickFilter("flagged");
    mail.selectAllVisible();
    expect([...mail.selection.selected]).toEqual([keys[1], keys[2]]);
    mail.clearSelection();
    expect([...mail.selection.selected]).toEqual([]);
    expect(mail.selection.selectionAnchor).toBeNull();
  });

  it("ranges and cursor movement use the visible rows", () => {
    mail.setQuickFilter("flagged");
    mail.selectRow(keys[1], false, false);
    mail.selectRow(keys[2], false, true);
    expect([...mail.selection.selected]).toEqual([keys[1], keys[2]]);
    mail.selection.cursorKey = keys[1];
    mail.moveCursor(1);
    expect(mail.selection.cursorKey).toBe(keys[2]);
  });

  it("applies bulk flag and delete to the given rows only", async () => {
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    const flag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    await mail.setFlagged([keys[0], keys[3]], true);
    expect(flag).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 4, 5)], "flagged", true);
    expect(mail.list.messages.map((m) => m.flagged)).toEqual([true, true, true, true]);
    mail.accounts.folders = { a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    await mail.deleteRows([keys[0], keys[1]]);
    expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 2, 5)], false);
    expect(mail.list.messages.map((m) => uidOfRow(m))).toEqual([3, 4]);
    expect(mail.list.total).toBe(2);
  });

  it("marks only the given rows read or unread", async () => {
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    const flag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    select(mail, [keys[0], keys[2]]);
    await mail.setSeen([keys[3]], true);
    expect(flag).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 4, 5)], "seen", true);
  });

  it("the mark-read shortcut path (setSeen on the selection) is one batch call", async () => {
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    const flag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    select(mail, [keys[0], keys[2]]);
    await mail.setSeen([...mail.selection.selected], true);
    expect(flag).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 3, 5)], "seen", true);
  });
});

describe("mark as read setting in open()", () => {
  let k1: string, k2: string;
  const seed = () => {
    resetStore(mail);
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.accounts.folders = { a: [{ path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true }] };
    mail.list.messages = [1, 2].map((uid) => live("a", "INBOX", uid, 1, { seen: false }));
    [k1, k2] = keysOf(mail.list.messages);
  };
  let flag: ReturnType<typeof vi.spyOn>;
  beforeEach(() => {
    vi.restoreAllMocks();
    vi.useFakeTimers();
    seed();
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(api, "getMessage").mockImplementation(async (r) => detailOf(r, { attachments: [{ name: "a.txt" }] as never }));
    flag = vi.spyOn(api, "setFlag").mockResolvedValue(null) as never;
  });
  afterEach(() => { vi.useRealTimers(); mail.closeReader(); mail.prefs.reading = { mode: "open", seconds: 2 }; });

  it("marks read immediately when set to open (previous behaviour)", async () => {
    mail.prefs.reading = { mode: "open", seconds: 2 };
    await mail.open(k1);
    expect(mail.list.messages[0].seen).toBe(true);
    expect(flag).not.toHaveBeenCalled();
  });

  it("marks read after N seconds and cancels when another message opens", async () => {
    mail.prefs.reading = { mode: "delay", seconds: 2 };
    await mail.open(k1);
    expect(mail.list.messages[0].seen).toBe(false);
    expect(flag).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1)], "seen", false); // undoes the server-side read of get_message
    await vi.advanceTimersByTimeAsync(1500);
    await mail.open(k2);
    await vi.advanceTimersByTimeAsync(1999);
    expect(mail.list.messages[0].seen).toBe(false);
    expect(mail.list.messages[1].seen).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(mail.list.messages[1].seen).toBe(true);
    expect(mail.list.messages[0].seen).toBe(false);
    expect(flag).toHaveBeenLastCalledWith([ref("a", "INBOX", 2)], "seen", true);
  });

  it("does not mark read when the reader closes before the delay", async () => {
    mail.prefs.reading = { mode: "delay", seconds: 2 };
    await mail.open(k1);
    mail.closeReader();
    await vi.advanceTimersByTimeAsync(5000);
    expect(mail.list.messages[0].seen).toBe(false);
    expect(flag).toHaveBeenCalledTimes(1);
  });

  it("never marks read when manual", async () => {
    mail.prefs.reading = { mode: "manual", seconds: 2 };
    await mail.open(k1);
    await vi.advanceTimersByTimeAsync(60000);
    expect(mail.list.messages[0].seen).toBe(false);
    expect(flag).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1)], "seen", false);
  });

  it("records that the opened message has attachments", async () => {
    await mail.open(k1);
    expect(mail.list.messages[0].hasAttachments).toBe(true);
  });

  it("opening sets the ref and the detail carries the same ref", async () => {
    await mail.open(k1);
    expect(mail.reader.openRef).toEqual(ref("a", "INBOX", 1));
    expect(mail.reader.detail && refOf(mail.reader.detail)).toEqual(ref("a", "INBOX", 1));
    expect([...mail.reader.detailCache.keys()]).toEqual([refKey(ref("a", "INBOX", 1))]);
  });

  it("persists reading changes through setReading", () => {
    mail.setReading({ mode: "delay", seconds: 500 });
    expect(mail.prefs.reading).toEqual({ mode: "delay", seconds: 60 });
  });
});

describe("drag from cached rows and across accounts", () => {
  const archiveFolders = () => {
    mail.accounts.folders = { ...mail.accounts.folders, a: [...mail.accounts.folders.a, { path: "Archive", name: "Archive", delimiter: "/", role: "archive", selectable: true }] };
  };
  const inbox = { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox" as const, selectable: true };

  beforeEach(() => {
    vi.restoreAllMocks();
    resetStore(mail);
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.accounts.folders = {
      a: [{ path: "Target", name: "Target", delimiter: "/", role: null, selectable: true }],
      b: [{ path: "Other", name: "Other", delimiter: "/", role: null, selectable: true }],
    };
    mail.accounts.items = [{ id: "a", email: "a@x" }, { id: "b", email: "b@x" }] as never;
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
  });

  it("starts a drag on a cached row, refreshes, then moves the live row of the same generation", async () => {
    mail.list.messages = [cachedRow("a", "INBOX", 7, 5)];
    mail.list.total = 1;
    const k = rowKey(mail.list.messages[0]);
    const refresh = vi.spyOn(mail, "loadList").mockImplementation(async () => {
      mail.list.messages = [live("a", "INBOX", 7, 5)];
    });
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove(k, 1, 0, 0);
    expect(mail.updatePointerMove(1, 20, 0)).toBe(true);
    expect(mail.ui.dragRows).toEqual([k]);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(refresh).toHaveBeenCalledOnce();
    // The row id of the index row is the live row's: the drop moves the live message of the same generation.
    expect(move).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 7, 5)], "Target");
  });

  it("never moves cached rows when the server cannot confirm them or the generation changed", async () => {
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.list.messages = [cachedRow("a", "INBOX", 7, 5)];
    vi.spyOn(mail, "loadList").mockResolvedValue(); // still display-only (offline)
    mail.beginPointerMove(rowKey(mail.list.messages[0]), 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(move).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledTimes(1);

    mail.list.messages = [cachedRow("a", "INBOX", 7, 5)];
    vi.spyOn(mail, "loadList").mockImplementation(async () => {
      mail.list.messages = [live("a", "INBOX", 7, 6)];
    });
    mail.beginPointerMove(rowKey(mail.list.messages[0]), 2, 0, 0);
    mail.updatePointerMove(2, 20, 0);
    await mail.endPointerMove(2, { accountId: "a", folder: "Target" });
    expect(move).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledTimes(2);
  });

  it("dropping a unified row on another account's folder uses the cross-account move", async () => {
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [live("a", "INBOX", 1, 9)];
    const k = rowKey(mail.list.messages[0]);
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([{ uid: 1, status: "moved" } as never]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    vi.spyOn(toasts, "show").mockImplementation(() => 0);
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    mail.beginPointerMove(k, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.endPointerMove(1, { accountId: "b", folder: "Other" });
    expect(across).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 9)], "b", "Other");
    expect(same).not.toHaveBeenCalled();
    expect(toasts.success).toHaveBeenCalled();
  });

  it("highlights only valid folders and Escape (cancel) clears the drag and the highlight", () => {
    mail.list.messages = [live("a", "INBOX", 7, 5)];
    mail.beginPointerMove(rowKey(mail.list.messages[0]), 1, 0, 0);
    mail.updateDragHover({ accountId: "a", folder: "Target" });
    expect(mail.ui.dragHover).toBeNull(); // not dragging yet
    mail.updatePointerMove(1, 20, 0);
    mail.updateDragHover({ accountId: "a", folder: "Target" });
    expect(mail.ui.dragHover).toEqual({ accountId: "a", folder: "Target" });
    mail.updateDragHover({ accountId: "a", folder: "Missing" });
    expect(mail.ui.dragHover).toBeNull();
    mail.updateDragHover({ accountId: "b", folder: "Other" });
    mail.cancelPointerMove();
    expect(mail.ui.dragRows).toEqual([]);
    expect(mail.ui.dragHover).toBeNull();
  });

  it("a search that replaces the list without the dragged message cancels the drag: no move API is called", async () => {
    mail.list.messages = [live("a", "INBOX", 7, 5)];
    vi.spyOn(api, "searchMessages").mockResolvedValue({ messages: [raw(8, { subject: "other message" })], total: 1, uidValidity: 5 } as never);
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove(rowKey(mail.list.messages[0]), 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.search("hello");
    expect(mail.ui.dragRows).toEqual([]);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(across).not.toHaveBeenCalled();
    expect(same).not.toHaveBeenCalled();
  });

  it("a list replaced by another folder's rows with a reused UID is refused with a toast", async () => {
    mail.list.messages = [live("a", "INBOX", 7, 5)];
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove(rowKey(mail.list.messages[0]), 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    // Replaced without going through a cancelling path: the drop still compares identities.
    mail.list.messages = [live("b", "Other", 7, 5)];
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(same).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledOnce();
  });

  it("same-account drag sends the verified generation and shows the backend refusal", async () => {
    mail.list.messages = [live("a", "INBOX", 7, 5)];
    const k = rowKey(mail.list.messages[0]);
    const same = vi.spyOn(api, "moveMessages").mockRejectedValue(typedError("stale_folder", "The folder changed on the server"));
    vi.spyOn(mail, "loadList").mockResolvedValue();
    mail.accounts.folders = { ...mail.accounts.folders, a: [...mail.accounts.folders.a, inbox] };
    mail.beginPointerMove(k, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(same).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 7, 5)], "Target");
    expect(toasts.error).toHaveBeenCalledOnce();
    expect(String((toasts.error as unknown as { mock: { calls: string[][] } }).mock.calls[0][0])).toContain("The folder changed on the server");
    expect(mail.list.find(k)).toBeDefined();
  });

  it("does not highlight the source folder, and Escape before the threshold disarms the gesture", async () => {
    mail.list.messages = [live("a", "INBOX", 7, 5)];
    const k = rowKey(mail.list.messages[0]);
    mail.accounts.folders = { ...mail.accounts.folders, a: [...mail.accounts.folders.a, inbox] };
    mail.beginPointerMove(k, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    mail.updateDragHover({ accountId: "a", folder: "INBOX" });
    expect(mail.ui.dragHover).toBeNull();
    mail.updateDragHover({ accountId: "a", folder: "Target" });
    expect(mail.ui.dragHover).toEqual({ accountId: "a", folder: "Target" });
    mail.cancelPointerMove();

    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove(k, 2, 0, 0);
    expect(mail.ui.pointerArmed).toBe(true);
    mail.cancelPointerMove(); // what Escape does
    expect(mail.ui.pointerArmed).toBe(false);
    expect(mail.updatePointerMove(2, 40, 0)).toBe(false);
    await mail.endPointerMove(2, { accountId: "a", folder: "Target" });
    expect(same).not.toHaveBeenCalled();
  });

  it("menu moves without a known generation sync the list first and are refused when it still has none", async () => {
    mail.list.messages = [live("a", "INBOX", 7, null)];
    const k = rowKey(mail.list.messages[0]);
    expect(mail.list.messages[0].state).toBe("display"); // display-only: no identity
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    const refresh = vi.spyOn(mail, "loadList").mockResolvedValue();
    await mail.moveSelected("a", "Target", [k]);
    expect(same).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledOnce();
    expect(String((toasts.error as unknown as { mock: { calls: string[][] } }).mock.calls[0][0])).toContain("nothing was changed");
    expect(refresh).toHaveBeenCalledOnce(); // the one "sync first" step
    expect(mail.list.find(k)).toBeDefined();
  });

  it("moving one message sends its ref", async () => {
    mail.list.messages = [live("a", "INBOX", 7, 5)];
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.moveSelected("a", "Target", [rowKey(mail.list.messages[0])]);
    expect(same).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 7, 5)], "Target");
  });

  it("a unified row replaced by the same UID of another generation between pointer-down and threshold is never dragged or moved", async () => {
    mail.list.unified = true;
    mail.list.current = null;
    archiveFolders();
    mail.list.messages = [live("a", "INBOX", 7, 5)];
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove(rowKey(mail.list.messages[0]), 1, 0, 0);
    // A refresh swaps in UID 7 of generation 6: another message, another id.
    mail.list.messages = [live("a", "INBOX", 7, 6)];
    expect(mail.updatePointerMove(1, 20, 0)).toBe(false);
    expect(mail.ui.dragRows).toEqual([]);
    mail.updateDragHover({ accountId: "a", folder: "Archive" });
    expect(mail.ui.dragHover).toBeNull();
    await mail.endPointerMove(1, { accountId: "a", folder: "Archive" });
    expect(across).not.toHaveBeenCalled();
    expect(same).not.toHaveBeenCalled();
  });

  it("a whole selection is snapshotted at pointer-down: one replaced row cancels the drag", async () => {
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [live("a", "INBOX", 7, 5), live("a", "INBOX", 8, 5)];
    select(mail, keysOf(mail.list.messages));
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    mail.beginPointerMove([...mail.selection.selected][0], 1, 0, 0);
    mail.list.messages = [live("a", "INBOX", 7, 5), live("a", "INBOX", 8, 6)];
    expect(mail.updatePointerMove(1, 20, 0)).toBe(false);
    await mail.endPointerMove(1, { accountId: "a", folder: "Target" });
    expect(same).not.toHaveBeenCalled();
  });

  it("a refresh that changes a snapshotted row's generation cancels an armed gesture", async () => {
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [live("a", "INBOX", 7, 5)];
    vi.spyOn(api, "listMessages").mockResolvedValue({ folder: "INBOX", total: 1, page: 0, pageSize: 50, uidValidity: 6, messages: [raw(7)] });
    mail.beginPointerMove(rowKey(mail.list.messages[0]), 1, 0, 0);
    expect(mail.ui.pointerArmed).toBe(true);
    await mail.loadList();
    expect(mail.ui.pointerArmed).toBe(false);
    expect(mail.updatePointerMove(1, 20, 0)).toBe(false);
  });

  it("a refresh that keeps the very same message keeps the armed gesture", async () => {
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [live("a", "INBOX", 7, 5)];
    vi.spyOn(api, "listMessages").mockResolvedValue({ folder: "INBOX", total: 1, page: 0, pageSize: 50, uidValidity: 5, messages: [raw(7, { seen: true })] });
    mail.beginPointerMove(rowKey(mail.list.messages[0]), 1, 0, 0);
    await mail.loadList();
    expect(mail.ui.pointerArmed).toBe(true);
  });

  it("rejects a drag whose rows come from one folder under two generations: nothing moves, the list refreshes", async () => {
    mail.list.unified = true;
    mail.list.current = null;
    archiveFolders();
    mail.list.messages = [live("a", "INBOX", 7, 5), live("a", "INBOX", 8, 6)];
    const [k7, k8] = keysOf(mail.list.messages);
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    const refresh = vi.spyOn(mail, "loadList").mockResolvedValue();
    select(mail, [k8, k7]);
    mail.beginPointerMove(k8, 1, 0, 0);
    mail.updatePointerMove(1, 20, 0);
    await mail.endPointerMove(1, { accountId: "a", folder: "Archive" });
    expect(across).not.toHaveBeenCalled();
    expect(same).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledWith("The list changed; refresh and try again.");
    expect(refresh).toHaveBeenCalledOnce();

    // The Move menu path is refused the same way.
    await mail.moveSelected("a", "Archive", [k8, k7]);
    expect(same).not.toHaveBeenCalled();
    expect(refresh).toHaveBeenCalledTimes(2);
  });

  it("load more with a newer generation of a shown folder reloads instead of keeping stale rows next to new ones", async () => {
    mail.list.unified = true;
    mail.list.current = null;
    archiveFolders();
    mail.accounts.items = [{ id: "a", email: "a@x" }] as never;
    mail.list.messages = [live("a", "INBOX", 7, 5)];
    mail.list.unifiedCursor = { a: 1 } as never;
    const page = (validity: number, ...ms: ReturnType<typeof raw>[]) => ({
      folder: "INBOX", total: ms.length, page: 0, pageSize: 50, uidValidity: validity, messages: ms,
    });
    const list = vi.spyOn(api, "listMessages")
      .mockResolvedValueOnce(page(6, raw(8)))
      .mockResolvedValue(page(6, raw(8), raw(7)));
    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.loadMore();
    expect(list).toHaveBeenCalledTimes(2);
    // Every visible row of that folder now has the new generation; the stale UID 7 gen 5 is gone.
    expect(mail.list.messages.map((m) => [uidOfRow(m), m.state === "live" ? m.ref.uidValidity : null])).toEqual([[8, 6], [7, 6]]);
    expect(across).not.toHaveBeenCalled();
    expect(same).not.toHaveBeenCalled();
  });

  it("a generation-changing reload of the unified list clears selection, cursor and reader; Move then reaches no message", async () => {
    mail.accounts.items = [{ id: "a", email: "a@x" }] as never;
    archiveFolders();
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    const unified = (validity: number) => ({ folder: "INBOX", total: 1, page: 0, pageSize: 50, uidValidity: validity, messages: [raw(7)] });
    const list = vi.spyOn(api, "listMessages").mockResolvedValue(unified(5));
    await mail.selectUnified("all");
    const firstRow = mail.list.messages[0].id;
    select(mail, [firstRow]);
    mail.selection.cursorKey = firstRow;
    mail.reader.openKey = firstRow;
    mail.reader.openRef = refOfRow(mail.list.messages[0]);

    list.mockResolvedValue(unified(6)); // the folder was recreated: UID 7 is another message
    await mail.loadList();
    expect(mail.list.messages[0].id).not.toBe(firstRow);
    expect([...mail.selection.selected]).toEqual([]);
    expect(mail.selection.cursorKey).toBeNull();
    expect(mail.reader.openKey).toBeNull();
    expect(mail.reader.openRef).toBeNull();

    const across = vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([]);
    const same = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.moveSelected("a", "Archive");
    expect(same).not.toHaveBeenCalled();
    expect(across).not.toHaveBeenCalled();
  });

  it("a folder-search refresh cannot move a replacement through the old reader", async () => {
    const page = (uidValidity: number, subject: string) => ({ messages: [raw(7, { subject })], total: 1, uidValidity });
    vi.spyOn(api, "searchMessages")
      .mockResolvedValueOnce(page(5, "old message") as never)
      .mockResolvedValueOnce(page(6, "replacement") as never);
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.search("message");
    const k = mail.list.messages[0].id;
    select(mail, [k]);
    mail.selection.cursorKey = k;
    mail.reader.openKey = k;
    await mail.refresh();
    if (mail.reader.openKey !== null) await mail.moveSelected("a", "Target", [mail.reader.openKey]);
    expect(move).not.toHaveBeenCalled();
    expect(mail.reader.openKey).toBeNull();
    expect(mail.selection.cursorKey).toBeNull();
    expect([...mail.selection.selected]).toEqual([]);
  });

  it("cannot move a replacement after an unbound search page and clearSearch", async () => {
    const page = (subject: string, uidValidity?: number) => ({ messages: [raw(7, { subject })], total: 1, uidValidity });
    vi.spyOn(api, "searchMessages")
      .mockResolvedValueOnce(page("old message", 5) as never)
      .mockResolvedValueOnce(page("unbound result") as never);
    vi.spyOn(api, "listMessages").mockResolvedValueOnce(page("replacement", 6) as never);
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.search("message");
    mail.reader.openKey = mail.list.messages[0].id;
    await mail.refresh();
    expect(mail.list.messages[0].state).toBe("display"); // unbound: display-only
    await mail.clearSearch();
    if (mail.reader.openKey !== null) await mail.moveSelected("a", "Target", [mail.reader.openKey]);
    expect(move).not.toHaveBeenCalled();
    expect(mail.reader.openKey).toBeNull();
  });

  it("does not offer Reader Move on a replacement while displaying the old body", async () => {
    const uid = 7021;
    const page = (uidValidity: number, subject: string) => ({ uidValidity, total: 1, messages: [raw(uid, { seen: true, subject })] }) as never;
    vi.spyOn(api, "listMessages")
      .mockResolvedValueOnce(page(5, "old"))
      .mockResolvedValueOnce(page(6, "replacement"));
    vi.spyOn(api, "getMessage")
      .mockResolvedValueOnce(detailOf(ref("a", "INBOX", uid, 5), { subject: "old" }))
      .mockResolvedValueOnce(detailOf(ref("a", "INBOX", uid, 6), { subject: "replacement" }));
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(null as never);
    await mail.loadList();
    await mail.open(mail.list.messages[0].id);
    expect(mail.reader.detail?.subject).toBe("old");
    await mail.loadList();
    expect(mail.reader.openKey).toBeNull();
    expect(mail.reader.detail).toBeNull();
    await mail.open(mail.list.messages[0].id);
    if (mail.reader.detail?.subject === "old" && mail.reader.openKey !== null) {
      await mail.moveSelected("a", "Target", [mail.reader.openKey]);
    }
    expect(move).not.toHaveBeenCalled();
    expect(mail.reader.detail?.subject).toBe("replacement");
  });

  it("folder pagination of another generation reloads instead of appending", async () => {
    const list = vi.spyOn(api, "listMessages")
      .mockResolvedValueOnce({ uidValidity: 5, total: 60, messages: [raw(2)] } as never)
      .mockResolvedValueOnce({ uidValidity: 6, total: 2, messages: [raw(9)] } as never) // page 1: other generation
      .mockResolvedValueOnce({ uidValidity: 6, total: 2, messages: [raw(8), raw(7)] } as never); // the reload
    await mail.loadList();
    select(mail, keysOf(mail.list.messages));
    await mail.loadMore();
    expect(list).toHaveBeenCalledTimes(3);
    expect(mail.list.messages.map((m) => uidOfRow(m))).toEqual([8, 7]);
    expect([...mail.selection.selected]).toEqual([]);
    expect(mail.list.listValidity).toBe(6);
  });

  describe("unified reader against a folder that advanced its generation", () => {
    const stale = typedError("stale_folder", "The folder changed on the server");
    const unifiedPage = (validity: number) => ({
      folder: "INBOX", total: 1, page: 0, pageSize: 50, uidValidity: validity,
      messages: [raw(7, { seen: true })],
    });
    const setup = async () => {
      mail.accounts.items = [{ id: "a", email: "a@x" }] as never;
      vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
      vi.spyOn(api, "folderStatus").mockResolvedValue([]);
      const list = vi.spyOn(api, "listMessages").mockResolvedValue(unifiedPage(5));
      await mail.selectUnified("all");
      vi.spyOn(toasts, "error").mockImplementation(() => 0);
      return list;
    };

    it("open sends the row's ref, shows no body when refused, refreshes and closes the reader", async () => {
      const list = await setup();
      const get = vi.spyOn(api, "getMessage").mockImplementation(async (r) => {
        if (r.uidValidity === 5) throw stale; // the backend has advanced to 6
        return detailOf(r, { subject: "new" });
      });
      list.mockResolvedValue(unifiedPage(6));
      await mail.open(mail.list.messages[0].id);
      expect(get).toHaveBeenCalledExactlyOnceWith(ref("a", "INBOX", 7, 5), false);
      expect(mail.reader.detail).toBeNull();
      expect(mail.reader.openKey).toBeNull();
      expect(toasts.error).toHaveBeenCalledWith("The message changed on the server; the list was refreshed.");
      await vi.waitFor(() => expect(refOfRow(mail.list.messages[0])?.uidValidity).toBe(6));
    });

    it("showRemoteImages uses the open message's ref and a refusal refreshes without showing a body", async () => {
      const list = await setup();
      const get = vi.spyOn(api, "getMessage").mockResolvedValueOnce(detailOf(ref("a", "INBOX", 7, 5), { subject: "old", remoteImages: "blocked" as never }));
      await mail.open(mail.list.messages[0].id);
      expect(mail.reader.detail?.subject).toBe("old");
      get.mockRejectedValueOnce(stale);
      list.mockResolvedValue(unifiedPage(6));
      await mail.showRemoteImages();
      expect(get).toHaveBeenLastCalledWith(ref("a", "INBOX", 7, 5), true);
      expect(mail.reader.detail).toBeNull();
      expect(mail.reader.openKey).toBeNull();
      await vi.waitFor(() => expect(refOfRow(mail.list.messages[0])?.uidValidity).toBe(6));
    });

    it("a showRemoteImages response for a row that changed generation meanwhile is not shown and never serves the new row", async () => {
      const list = await setup();
      const old = ref("a", "INBOX", 7, 5);
      const get = vi.spyOn(api, "getMessage").mockResolvedValueOnce(detailOf(old, { subject: "old" }));
      await mail.open(mail.list.messages[0].id);
      let release!: (v: never) => void;
      get.mockImplementationOnce(() => new Promise((r) => { release = r as never; }));
      expect(mail.reader.detail?.subject).toBe("old");
      const pending = mail.showRemoteImages();
      list.mockResolvedValue(unifiedPage(6));
      await mail.loadList();
      release(detailOf(old, { subject: "late old" }) as never);
      await pending;
      expect(mail.reader.detail?.subject).not.toBe("late old");
      expect(mail.reader.detailCache.get(refKey(ref("a", "INBOX", 7, 6)))).toBeUndefined();
    });
  });
});

describe("Shift+arrow extends the selection", () => {
  beforeEach(() => {
    resetStore(mail);
    mail.list.messages = [live("a", "INBOX", 4, 1), live("a", "INBOX", 3, 1), live("a", "INBOX", 2, 1), live("a", "INBOX", 1, 1)];
  });

  it("grows from the cursor row and shrinks back, moving the cursor", () => {
    const k = mail.list.messages.map(rowKey);
    mail.selection.cursorKey = k[1];
    mail.extendSelection(1);
    mail.extendSelection(1);
    expect([...mail.selection.selected]).toEqual([k[1], k[2], k[3]]);
    expect(mail.selection.cursorKey).toBe(k[3]);
    mail.extendSelection(-1);
    expect([...mail.selection.selected]).toEqual([k[1], k[2]]);
    expect(mail.selection.cursorKey).toBe(k[2]);
  });

  it("starts at the open message when there is no cursor, and goes upwards too", () => {
    const k = mail.list.messages.map(rowKey);
    mail.reader.openKey = k[2];
    mail.extendSelection(-1);
    expect([...mail.selection.selected].sort()).toEqual([k[1], k[2]].sort());
    expect(mail.selection.cursorKey).toBe(k[1]);
  });

  it("keeps the anchor of an earlier click", () => {
    const k = mail.list.messages.map(rowKey);
    mail.selection.selectionAnchor = k[0];
    mail.selection.cursorKey = k[0];
    mail.extendSelection(1);
    expect([...mail.selection.selected].sort()).toEqual([k[0], k[1]].sort());
  });
});
