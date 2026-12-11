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
    ({ accountId: "a", folder: "Trash", uid, rowId, subject: "s", from: [], to: [], date: null, seen: true, flagged: false, answered: false, size: 0 }) as never;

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
    expect(del).toHaveBeenCalledExactlyOnceWith("a", "Trash", [1]);
    expect(toasts.success).toHaveBeenCalledWith("Moved to Trash");
  });
});
