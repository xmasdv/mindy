import { describe, expect, it } from "vitest";
import { deleteToastText, needsPermanentConfirm, permanentDeleteText, resolveOutcome } from "./delete-confirm";

describe("permanent delete confirmation", () => {
  it("asks only when a folder is the Trash", () => {
    expect(needsPermanentConfirm(["trash"])).toBe(true);
    expect(needsPermanentConfirm(["inbox", "trash"])).toBe(true);
    expect(needsPermanentConfirm(["inbox", "junk", null, undefined])).toBe(false);
    expect(needsPermanentConfirm([])).toBe(false);
  });

  it("uses the agreed wording", () => {
    expect(permanentDeleteText(3).message.es).toBe("Eliminar definitivamente 3 correos. No se puede deshacer.");
    expect(permanentDeleteText(1).message.es).toBe("Eliminar definitivamente 1 correo. No se puede deshacer.");
    expect(permanentDeleteText(2).message.en).toBe("Permanently delete 2 messages. This can't be undone.");
  });

  it("the backend result decides the toast, with a fallback for no answer", () => {
    expect(resolveOutcome("trashed", true)).toBe("trashed");
    expect(resolveOutcome("deleted", false)).toBe("deleted");
    expect(resolveOutcome(undefined, true)).toBe("deleted");
    expect(resolveOutcome(null, false)).toBe("trashed");
    expect(deleteToastText("trashed", 1).en).toBe("Moved to Trash");
    expect(deleteToastText("deleted", 1).es).toBe("Mensaje eliminado permanentemente");
    expect(deleteToastText("deleted", 4).en).toBe("4 messages deleted permanently");
    expect(deleteToastText("trashed", 4).es).toBe("4 mensajes movidos a la papelera");
  });
});

import { vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

describe("a single permanent delete asks first", () => {
  const row = (rowId: number, uid: number) =>
    ({ accountId: "a", folder: "Trash", uid, rowId, uidValidity: 9, subject: "s", from: [], to: [], date: null, seen: true, flagged: false, answered: false, size: 0 }) as never;

  function seed() {
    vi.restoreAllMocks();
    mail.unified = true;
    mail.current = null;
    mail.messages = [row(101, 1), row(102, 2)];
    mail.total = 2;
    mail.selectedRows = [];
    mail.openUid = null;
    mail.pendingDelete = null;
    mail.folders = { a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
  }

  it("shows the dialog, calls nothing, and cancel leaves the message", () => {
    seed();
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("deleted");
    mail.requestDelete(101, true);
    expect(mail.pendingDelete).toEqual([101]);
    expect(del).not.toHaveBeenCalled();
    mail.pendingDelete = null;
    expect(mail.messages).toHaveLength(2);
    expect(del).not.toHaveBeenCalled();
  });

  it("confirming deletes and the toast follows the backend's answer", async () => {
    seed();
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("trashed");
    mail.requestDelete(101, true);
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledExactlyOnceWith("a", "Trash", [1], true, 9);
    expect(toasts.success).toHaveBeenCalledWith("Moved to Trash");
  });
});

import { isConfirmPermanent } from "./delete-confirm";

describe("the backend decides when a delete is permanent", () => {
  const msg = (rowId: number, uid: number) =>
    ({ accountId: "a", folder: "Work", uid, rowId, uidValidity: 9, subject: "s", from: [], to: [], date: null, seen: true, flagged: false, answered: false, size: 0 }) as never;

  function seed() {
    vi.restoreAllMocks();
    mail.unified = true;
    mail.current = null;
    mail.messages = [msg(101, 1), msg(102, 2)];
    mail.total = 2;
    mail.selectedRows = [];
    mail.openUid = null;
    mail.pendingDelete = null;
    // No Trash known yet: the user is asked and picks the very folder the messages are in.
    mail.folders = { a: [{ path: "Work", name: "Work", delimiter: "/", role: null, selectable: true }] };
    vi.spyOn(mail, "ensureRole").mockImplementation(async () => {
      mail.folders = { a: [{ path: "Work", name: "Work", delimiter: "/", role: "trash", selectable: true }] };
      return true;
    });
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
    vi.spyOn(toasts, "info").mockImplementation(() => 0);
    return vi.spyOn(api, "deleteMessages").mockImplementation(async (_a, _f, _u, allow) => {
      if (!allow) throw "confirm-permanent-delete";
      return "deleted";
    });
  }

  it("recognises the typed refusal", () => {
    expect(isConfirmPermanent("confirm-permanent-delete")).toBe(true);
    expect(isConfirmPermanent(new Error("confirm-permanent-delete"))).toBe(true);
    expect(isConfirmPermanent("Mail server error: no")).toBe(false);
  });

  it("single: source chosen as Trash mid-delete asks, cancel makes no second call", async () => {
    const del = seed();
    mail.requestDelete(101, true);
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([101]));
    expect(del).toHaveBeenCalledExactlyOnceWith("a", "Work", [1]);
    expect(mail.messages.map((m) => m.rowId)).toEqual([101, 102]);
    mail.pendingDelete = null; // Cancel
    await Promise.resolve();
    expect(del).toHaveBeenCalledTimes(1);
    expect(toasts.error).not.toHaveBeenCalled();
  });

  it("single: confirming calls again with permission", async () => {
    const del = seed();
    mail.requestDelete(101, true);
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([101]));
    await mail.confirmDelete();
    expect(del).toHaveBeenLastCalledWith("a", "Work", [1], true, 9);
    expect(mail.messages.map((m) => m.rowId)).toEqual([102]);
  });

  it("bulk: same flow, cancel makes no second call and keeps every message", async () => {
    const del = seed();
    mail.selectedRows = [101, 102];
    mail.requestDelete();
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([101, 102]));
    expect(del).toHaveBeenCalledExactlyOnceWith("a", "Work", [1, 2]);
    expect(mail.messages.map((m) => m.rowId)).toEqual([101, 102]);
    mail.pendingDelete = null;
    await Promise.resolve();
    expect(del).toHaveBeenCalledTimes(1);
    expect(toasts.success).not.toHaveBeenCalled();
  });

  it("bulk: confirming calls again with permission", async () => {
    const del = seed();
    mail.selectedRows = [101, 102];
    mail.requestDelete();
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([101, 102]));
    await mail.confirmDelete();
    expect(del).toHaveBeenLastCalledWith("a", "Work", [1, 2], true, 9);
    expect(mail.messages).toHaveLength(0);
  });

  it("without a known folder generation the confirmed retry is refused locally", async () => {
    const del = seed();
    mail.messages = [{ ...(msg(101, 1) as object), uidValidity: null } as never];
    mail.requestDelete(101, true);
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([101]));
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1); // only the unconfirmed attempt
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("Nothing was deleted"));
    expect(mail.messages).toHaveLength(1);
  });

  it("a validity mismatch from the server keeps the message and refreshes the list", async () => {
    const del = seed();
    const load = vi.spyOn(mail, "loadList").mockResolvedValue();
    del.mockImplementation(async (_a, _f, _u, allow) => {
      if (!allow) throw "confirm-permanent-delete";
      throw "Mail server error: The folder changed on the server; refresh the list and try again";
    });
    mail.requestDelete(101, true);
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([101]));
    await mail.confirmDelete();
    expect(mail.pendingDelete).toBeNull();
    expect(load).toHaveBeenCalled();
    expect(mail.messages.map((m) => m.rowId)).toEqual([101, 102]);
  });

  it("navigating away clears the prompt for good, not just hides it", async () => {
    const del = seed();
    mail.unified = false;
    mail.current = { accountId: "a", folder: "Work" };
    mail.requestDelete(101, true);
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([101]));
    vi.spyOn(mail, "loadList").mockResolvedValue();
    await mail.selectFolder("a", "Other");
    mail.current = { accountId: "a", folder: "Work" }; // back to the origin
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
  });
});
