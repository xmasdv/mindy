import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { deleteNeedsConfirm, deleteSummary, showBackToList } from "./list-actions";
import reader from "./components/Reader.svelte?raw";
import toolbar from "./components/SelectionToolbar.svelte?raw";
import list from "./components/MessageList.svelte?raw";
import { keysOf, live, ref, resetStore, typedError } from "./test-support";
import { replaceRows } from "./mail/list";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

import page from "../routes/+page.svelte?raw";

let k: number[] = [];
const seed = (folderRole: string | null = null) => {
  vi.restoreAllMocks();
  resetStore(mail);
  mail.unified = true;
  mail.current = null;
  mail.messages = [live("a", "INBOX", 1, 5), live("a", "INBOX", 2, 5), live("b", "INBOX", 1, 5), live("a", "INBOX", 3, 5)].map((m) => ({ ...m, seen: true }));
  k = keysOf(mail.messages);
  mail.total = 4;
  const f = [{ path: "INBOX", name: "INBOX", delimiter: "/", role: folderRole, selectable: true }];
  const trash = { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true };
  mail.folders = { a: [...f, trash], b: [...f, trash] };
  vi.spyOn(mail, "refreshStatus").mockResolvedValue();
  vi.spyOn(toasts, "error").mockImplementation(() => 0);
  vi.spyOn(toasts, "success").mockImplementation(() => 0);
  vi.spyOn(toasts, "info").mockImplementation(() => 0);
};

describe("bulk delete", () => {
  beforeEach(() => seed());

  it("Delete on a selected row deletes the whole selection, grouped per account", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    mail.selectedRows = [k[0], k[1], k[2]];
    mail.requestDelete(k[1]);
    await vi.waitFor(() => expect(keysOf(mail.messages)).toEqual([k[3]]));
    expect(del).toHaveBeenCalledTimes(2);
    expect(del).toHaveBeenCalledWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 2, 5)], false);
    expect(del).toHaveBeenCalledWith([ref("b", "INBOX", 1, 5)], false);
    expect(mail.selectedRows).toEqual([]);
    expect(mail.pendingDelete).toBeNull();
  });

  it("Delete on a row outside the selection deletes only that row", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    mail.selectedRows = [k[0], k[1]];
    mail.requestDelete(k[3]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 3, 5)], false));
    expect(keysOf(mail.messages)).toEqual([k[0], k[1], k[2]]);
  });

  it("the toolbar action (no row) uses the selection", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    mail.selectedRows = [k[0], k[3]];
    mail.requestDelete();
    await vi.waitFor(() => expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 3, 5)], false));
  });

  it("reports partial failures and keeps the failed messages", async () => {
    vi.spyOn(api, "deleteMessages").mockImplementation(async (refs) => {
      if (refs[0].accountId === "b") throw typedError("refused");
      return undefined as never;
    });
    await mail.deleteRows([k[0], k[1], k[2]]);
    expect(keysOf(mail.messages)).toEqual([k[2], k[3]]);
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("The server refused the request."));
    expect(toasts.info).toHaveBeenCalledWith("2 messages moved to Trash; 1 could not be deleted");
  });

  it("opens the message that took the place of the open one", async () => {
    vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    const open = vi.spyOn(mail, "open").mockImplementation(async (row) => { mail.openKey = row; });
    mail.openKey = k[0];
    mail.openRef = mail.messages[0].ref!;
    await mail.deleteRows([k[0], k[1]]);
    expect(open).toHaveBeenCalledExactlyOnceWith(k[2]);
  });

  it("drops a permanent-delete retry if the list was replaced and that message is gone", async () => {
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    replaceRows(mail, [live("a", "INBOX", 7, 5)]);
    const seven = keysOf(mail.messages)[0];
    let refuse!: (error: Error) => void;
    const del = vi.spyOn(api, "deleteMessages")
      .mockImplementationOnce(() => new Promise((_, reject) => { refuse = reject; }))
      .mockResolvedValue("deleted");
    const first = mail.deleteRows([seven]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    mail.current = { accountId: "b", folder: "Trash" };
    replaceRows(mail, [live("b", "Trash", 7, 5)]); // the same UID, another folder: another message
    refuse(typedError("confirm_permanent_delete"));
    await first;
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
    expect(mail.messages).toHaveLength(1);
  });

  it("a bulk retry is dropped the same way when the list changed before confirming", async () => {
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    replaceRows(mail, [live("a", "INBOX", 7, 5), live("a", "INBOX", 8, 5)]);
    const keys = keysOf(mail.messages);
    const del = vi.spyOn(api, "deleteMessages").mockRejectedValueOnce(typedError("confirm_permanent_delete")).mockResolvedValue("deleted");
    await mail.deleteRows(keys);
    expect(mail.pendingDelete).toEqual(keys);
    mail.current = { accountId: "b", folder: "Trash" };
    replaceRows(mail, [live("b", "Trash", 7, 5), live("b", "Trash", 8, 5)]);
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
    expect(mail.messages).toHaveLength(2);
  });

  it("a refresh that keeps the same messages keeps the confirmation open", async () => {
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    replaceRows(mail, [live("a", "INBOX", 7, 5), live("a", "INBOX", 8, 5)]);
    const keys = keysOf(mail.messages);
    vi.spyOn(api, "deleteMessages").mockRejectedValueOnce(typedError("confirm_permanent_delete"));
    await mail.deleteRows(keys);
    replaceRows(mail, [live("a", "INBOX", 8, 5, { seen: true }), live("a", "INBOX", 7, 5, { seen: true })]);
    expect(mail.pendingDelete).toEqual(keys);
  });
});

describe("bulk delete inside Trash", () => {
  beforeEach(() => seed("trash"));

  it("asks for confirmation before deleting permanently and deletes nothing yet", () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    mail.selectedRows = [k[0], k[1]];
    mail.requestDelete();
    expect(mail.pendingDelete).toEqual([k[0], k[1]]);
    expect(del).not.toHaveBeenCalled();
    expect(mail.messages).toHaveLength(4);
  });

  it("confirming deletes the pending rows", async () => {
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue(undefined as never);
    mail.selectedRows = [k[0], k[1]];
    mail.requestDelete();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 2, 5)], true);
    expect(mail.pendingDelete).toBeNull();
    expect(toasts.success).toHaveBeenCalledWith("2 messages deleted permanently");
  });

  it("cancelling keeps everything and the one dialog lives in the page", () => {
    mail.selectedRows = [k[0], k[1]];
    mail.requestDelete();
    mail.cancelDelete();
    expect(mail.pendingDelete).toBeNull();
    expect(mail.messages).toHaveLength(4);
    expect(page).toContain("permanentDeleteText(mail.pendingDelete.length)");
    expect(page).toContain("oncancel={() => mail.cancelDelete()}");
    expect(list).not.toContain("pendingDelete");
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
