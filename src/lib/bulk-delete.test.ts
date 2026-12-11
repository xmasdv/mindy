import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { deleteNeedsConfirm, deleteSummary, showBackToList } from "./list-actions";
import reader from "./components/Reader.svelte?raw";
import toolbar from "./components/SelectionToolbar.svelte?raw";
import list from "./components/MessageList.svelte?raw";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const msg = (accountId: string, folder: string, uid: number, rowId: number) =>
  ({ accountId, folder, uid, rowId, uidValidity: 5, subject: "s", from: [], to: [], date: null, seen: true, flagged: false, answered: false, size: 0 }) as never;

function seed(folderRole: string | null = null) {
  vi.restoreAllMocks();
  mail.unified = true;
  mail.current = null;
  mail.messages = [msg("a", "INBOX", 1, 101), msg("a", "INBOX", 2, 102), msg("b", "INBOX", 1, 103), msg("a", "INBOX", 3, 104)];
  mail.total = 4;
  mail.selectedRows = [];
  mail.openUid = null;
  mail.pendingDelete = null;
  const f = [{ path: "INBOX", name: "INBOX", delimiter: "/", role: folderRole, selectable: true }];
  const trash = { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true };
  mail.folders = { a: [...f, trash], b: [...f, trash] };
  vi.spyOn(mail, "refreshStatus").mockResolvedValue();
  vi.spyOn(toasts, "error").mockImplementation(() => 0);
  vi.spyOn(toasts, "success").mockImplementation(() => 0);
  vi.spyOn(toasts, "info").mockImplementation(() => 0);
}

describe("bulk delete", () => {
  beforeEach(() => seed());

  it("Delete on a selected row deletes the whole selection, grouped per account", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    mail.selectedRows = [101, 102, 103];
    mail.requestDelete(102);
    await vi.waitFor(() => expect(mail.messages.map((m) => m.rowId)).toEqual([104]));
    expect(del).toHaveBeenCalledTimes(2);
    expect(del).toHaveBeenCalledWith("a", "INBOX", [1, 2], false, 5);
    expect(del).toHaveBeenCalledWith("b", "INBOX", [1], false, 5);
    expect(mail.selectedRows).toEqual([]);
    expect(mail.pendingDelete).toBeNull();
  });

  it("Delete on a row outside the selection deletes only that row", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    mail.selectedRows = [101, 102];
    mail.requestDelete(104);
    await vi.waitFor(() => expect(del).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [3], false, 5));
    expect(mail.messages.map((m) => m.rowId)).toEqual([101, 102, 103]);
  });

  it("the toolbar action (no row) uses the selection", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    mail.selectedRows = [101, 104];
    mail.requestDelete();
    await vi.waitFor(() => expect(del).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1, 3], false, 5));
  });

  it("reports partial failures and keeps the failed messages", async () => {
    vi.spyOn(api, "deleteMessages").mockImplementation(async (account) => {
      if (account === "b") throw new Error("refused");
      return undefined as never;
    });
    await mail.deleteRows([101, 102, 103]);
    expect(mail.messages.map((m) => m.rowId)).toEqual([103, 104]);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("refused"));
    expect(toasts.info).toHaveBeenCalledWith("2 messages moved to Trash; 1 could not be deleted");
  });

  it("opens the message that took the place of the open one", async () => {
    vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    const open = vi.spyOn(mail, "open").mockImplementation(async (row) => { mail.openUid = row; });
    mail.openUid = 101;
    await mail.deleteRows([101, 102]);
    expect(open).toHaveBeenCalledExactlyOnceWith(103);
  });

  it("drops a permanent-delete retry if the same UID is now in another account", async () => {
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    mail.messages = [msg("a", "INBOX", 7, 7)];
    let refuse!: (error: Error) => void;
    const del = vi.spyOn(api, "deleteMessages")
      .mockImplementationOnce(() => new Promise((_, reject) => { refuse = reject; }))
      .mockResolvedValue("deleted");
    const first = mail.deleteMessage(7);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    mail.current = { accountId: "b", folder: "Trash" };
    mail.messages = [msg("b", "Trash", 7, 7)];
    refuse(new Error("confirm-permanent-delete"));
    await first;
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
    expect(mail.messages).toHaveLength(1);
  });

  it("a bulk retry is dropped the same way when the list changed before confirming", async () => {
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    mail.messages = [msg("a", "INBOX", 7, 7), msg("a", "INBOX", 8, 8)];
    const del = vi.spyOn(api, "deleteMessages").mockRejectedValueOnce(new Error("confirm-permanent-delete")).mockResolvedValue("deleted");
    await mail.deleteRows([7, 8]);
    expect(mail.pendingDelete).toEqual([7, 8]);
    mail.current = { accountId: "b", folder: "Trash" };
    mail.messages = [msg("b", "Trash", 7, 7), msg("b", "Trash", 8, 8)];
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
    expect(mail.messages).toHaveLength(2);
  });
});

describe("bulk delete inside Trash", () => {
  beforeEach(() => seed("trash"));

  it("asks for confirmation before deleting permanently and deletes nothing yet", () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    mail.selectedRows = [101, 102];
    mail.requestDelete();
    expect(mail.pendingDelete).toEqual([101, 102]);
    expect(del).not.toHaveBeenCalled();
    expect(mail.messages).toHaveLength(4);
  });

  it("confirming deletes the pending rows", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    mail.selectedRows = [101, 102];
    mail.requestDelete();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledExactlyOnceWith("a", "INBOX", [1, 2], true, 5);
    expect(mail.pendingDelete).toBeNull();
    expect(toasts.success).toHaveBeenCalledWith("2 messages deleted permanently");
  });

  it("the dialog states the count and cancelling keeps everything", () => {
    expect(list).toContain("permanentDeleteText(mail.pendingDelete.length)");
    expect(list).toContain("mail.pendingDelete.length");
    expect(list).toContain("oncancel={() => (mail.pendingDelete = null)}");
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

describe("selection toolbar and reader toolbar", () => {
  it("is one row with the requested actions and no old select + Mover button", () => {
    for (const s of ["Archive", "Junk", "Mark as read", "Mark as unread", "Move to…", "Delete", "Clear selection"]) expect(toolbar).toContain(s);
    expect(toolbar).toContain("seleccionados");
    expect(toolbar).toContain("flex-wrap: nowrap");
    expect(toolbar).toContain("mail.requestDelete()");
    expect(toolbar).toContain("disabled={mail.batchBusy}");
    expect(toolbar).not.toContain("Selected messages are from different accounts");
    expect(toolbar).not.toContain("<select");
    expect(list).not.toContain("<select");
    expect(list).toContain("<SelectionToolbar />");
  });
  it("the reader has no close X; Back appears only when the pane is hidden", () => {
    expect(reader).not.toContain('Close message');
    expect(reader).toContain("showBackToList(view.pane)");
    expect(reader.indexOf("showBackToList")).toBeLessThan(reader.indexOf('title={tr("Reply (Ctrl+R)"'));
    expect(showBackToList("hidden")).toBe(true);
    expect(showBackToList("right")).toBe(false);
    expect(showBackToList("bottom")).toBe(false);
  });
});
