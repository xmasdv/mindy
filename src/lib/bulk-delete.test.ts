import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { actionRows, deleteNeedsConfirm, deleteSummary, showBackToList } from "./list-actions";
import { select, keysOf, live, ref, refOfRow, resetStore, typedError } from "./test-support";
import { replaceRows } from "./mail/list";
import type { Folder, FolderRole } from "./types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));


let k: string[] = [];
const seed = (folderRole: FolderRole | null = null) => {
  vi.restoreAllMocks();
  resetStore(mail);
  mail.list.unified = true;
  mail.list.current = null;
  mail.list.messages = [live("a", "INBOX", 1, 5), live("a", "INBOX", 2, 5), live("b", "INBOX", 1, 5), live("a", "INBOX", 3, 5)].map((m) => ({ ...m, seen: true }));
  k = keysOf(mail.list.messages);
  mail.list.total = 4;
  const f: Folder[] = [{ path: "INBOX", name: "INBOX", delimiter: "/", role: folderRole, selectable: true }];
  const trash: Folder = { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true };
  mail.accounts.folders = { a: [...f, trash], b: [...f, trash] };
  vi.spyOn(mail, "refreshStatus").mockResolvedValue();
  vi.spyOn(toasts, "error").mockImplementation(() => 0);
  vi.spyOn(toasts, "success").mockImplementation(() => 0);
  vi.spyOn(toasts, "info").mockImplementation(() => 0);
};

describe("bulk delete", () => {
  beforeEach(() => seed());

  it("Delete on a selected row deletes the whole selection, grouped per account", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    select(mail, [k[0], k[1], k[2]]);
    await mail.requestDelete(actionRows(k[1], mail.selection.selected));
    await vi.waitFor(() => expect(keysOf(mail.list.messages)).toEqual([k[3]]));
    expect(del).toHaveBeenCalledTimes(2);
    expect(del).toHaveBeenCalledWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 2, 5)], false);
    expect(del).toHaveBeenCalledWith([ref("b", "INBOX", 1, 5)], false);
    expect([...mail.selection.selected]).toEqual([]);
    expect(mail.pendingDelete).toBeNull();
  });

  it("Delete on a row outside the selection deletes only that row", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    select(mail, [k[0], k[1]]);
    await mail.requestDelete(actionRows(k[3], mail.selection.selected));
    await vi.waitFor(() => expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 3, 5)], false));
    expect(keysOf(mail.list.messages)).toEqual([k[0], k[1], k[2]]);
  });

  it("the toolbar action (no row) uses the selection", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    select(mail, [k[0], k[3]]);
    await mail.requestDelete();
    await vi.waitFor(() => expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 3, 5)], false));
  });

  it("reports partial failures and keeps the failed messages", async () => {
    vi.spyOn(api, "deleteMessages").mockImplementation(async (refs) => {
      if (refs[0].accountId === "b") throw typedError("refused");
      return undefined as never;
    });
    await mail.deleteRows([k[0], k[1], k[2]]);
    expect(keysOf(mail.list.messages)).toEqual([k[2], k[3]]);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("The server refused the request."));
    expect(toasts.info).toHaveBeenCalledWith("2 messages moved to Trash; 1 could not be deleted");
  });

  it("opens the message that took the place of the open one", async () => {
    vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    const open = vi.spyOn(mail, "open").mockImplementation(async (row) => { mail.reader.openKey = row; });
    mail.reader.openKey = k[0];
    mail.reader.openRef = refOfRow(mail.list.messages[0]);
    await mail.deleteRows([k[0], k[1]]);
    expect(open).toHaveBeenCalledExactlyOnceWith(k[2]);
  });

  it("removes all accounts' rows and opens the neighbour before parallel IMAP deletes resolve, rolling back only failed accounts", async () => {
    let resolveA!: (v: unknown) => void;
    let rejectB!: (e: unknown) => void;
    const del = vi.spyOn(api, "deleteMessages").mockImplementation((refs) => {
      if (refs[0].accountId === "a") return new Promise((res) => { resolveA = res; }) as never;
      return new Promise((_, rej) => { rejectB = rej; }) as never;
    });
    const open = vi.spyOn(mail, "open").mockImplementation(async (row) => { mail.reader.openKey = row; });
    mail.reader.openKey = k[0];
    mail.reader.openRef = refOfRow(mail.list.messages[0]);

    const pending = mail.deleteRows([k[0], k[1], k[2]]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(2));

    // Both accounts' rows are already gone and the neighbour is already open before either IMAP call settles.
    expect(keysOf(mail.list.messages)).toEqual([k[3]]);
    expect(open).toHaveBeenCalledExactlyOnceWith(k[3]);

    resolveA(undefined);
    rejectB(typedError("refused"));
    await pending;

    // Only account b's row is rolled back; account a's rows stay deleted.
    expect(keysOf(mail.list.messages)).toEqual([k[2], k[3]]);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("The server refused the request."));
  });

  it("drops a permanent-delete retry if the list was replaced and that message is gone", async () => {
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    replaceRows(mail, [live("a", "INBOX", 7, 5)]);
    const seven = keysOf(mail.list.messages)[0];
    let refuse!: (error: Error) => void;
    const del = vi.spyOn(api, "deleteMessages")
      .mockImplementationOnce(() => new Promise((_, reject) => { refuse = reject; }))
      .mockResolvedValue("deleted");
    const first = mail.deleteRows([seven]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    mail.list.current = { accountId: "b", folder: "Trash" };
    replaceRows(mail, [live("b", "Trash", 7, 5)]); // the same UID, another folder: another message
    refuse(typedError("confirm_permanent_delete"));
    await first;
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
    expect(mail.list.messages).toHaveLength(1);
  });

  it("a bulk retry is dropped the same way when the list changed before confirming", async () => {
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    replaceRows(mail, [live("a", "INBOX", 7, 5), live("a", "INBOX", 8, 5)]);
    const keys = keysOf(mail.list.messages);
    const del = vi.spyOn(api, "deleteMessages").mockRejectedValueOnce(typedError("confirm_permanent_delete")).mockResolvedValue("deleted");
    await mail.deleteRows(keys);
    expect(mail.pendingDelete).toEqual(keys);
    mail.list.current = { accountId: "b", folder: "Trash" };
    replaceRows(mail, [live("b", "Trash", 7, 5), live("b", "Trash", 8, 5)]);
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
    expect(mail.list.messages).toHaveLength(2);
  });

  it("a refresh that keeps the same messages keeps the confirmation open", async () => {
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    replaceRows(mail, [live("a", "INBOX", 7, 5), live("a", "INBOX", 8, 5)]);
    const keys = keysOf(mail.list.messages);
    vi.spyOn(api, "deleteMessages").mockRejectedValueOnce(typedError("confirm_permanent_delete"));
    await mail.deleteRows(keys);
    replaceRows(mail, [live("a", "INBOX", 8, 5, { seen: true }), live("a", "INBOX", 7, 5, { seen: true })]);
    expect(mail.pendingDelete).toEqual(keys);
  });
});

describe("bulk delete inside Trash", () => {
  beforeEach(() => seed("trash"));

  it("asks for confirmation before deleting permanently and deletes nothing yet", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    select(mail, [k[0], k[1]]);
    await mail.requestDelete();
    expect(mail.pendingDelete).toEqual([k[0], k[1]]);
    expect(del).not.toHaveBeenCalled();
    expect(mail.list.messages).toHaveLength(4);
  });

  it("confirming deletes the pending rows", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    select(mail, [k[0], k[1]]);
    await mail.requestDelete();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 2, 5)], true);
    expect(mail.pendingDelete).toBeNull();
    expect(toasts.success).toHaveBeenCalledWith("2 messages deleted permanently");
  });

  it("cancelling keeps everything (the one dialog lives in the page: see routes/page.test.ts)", async () => {
    select(mail, [k[0], k[1]]);
    await mail.requestDelete();
    mail.cancelDelete();
    expect(mail.pendingDelete).toBeNull();
    expect(mail.list.messages).toHaveLength(4);
  });
});

describe("delete helpers", () => {
  it("confirms only for Trash", () => {
    expect(deleteNeedsConfirm(["trash", null])).toBe(true);
    expect(deleteNeedsConfirm(["inbox", null, undefined])).toBe(false);
  });
  it("summarises in both languages", () => {
    expect(deleteSummary(3, 0, false)).toEqual({ en: "3 messages moved to Trash", es: "3 mensajes movidos a la papelera" });
    expect(deleteSummary(2, 1, true).es).toBe("2 mensajes eliminados permanentemente; 1 no se pudieron eliminar");
  });
});

describe("reader Back button rule", () => {
  it("Back appears only when the list pane is hidden (the rendered toolbar is tested in components/Chrome.test.ts)", () => {
    expect(showBackToList("hidden")).toBe(true);
    expect(showBackToList("right")).toBe(false);
    expect(showBackToList("bottom")).toBe(false);
  });
});
