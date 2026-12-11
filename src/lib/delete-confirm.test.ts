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
    expect(del).toHaveBeenCalledExactlyOnceWith("a", "Work", [1], false, 9);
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
    expect(del).toHaveBeenCalledExactlyOnceWith("a", "Work", [1, 2], false, 9);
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

  it("without a known folder generation nothing is sent at all, and the list is refreshed", async () => {
    const del = seed();
    const load = vi.spyOn(mail, "loadList").mockResolvedValue();
    mail.messages = [{ ...(msg(101, 1) as object), uidValidity: null } as never];
    mail.requestDelete(101, true);
    await vi.waitFor(() => expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("Nothing was deleted")));
    expect(del).not.toHaveBeenCalled();
    expect(load).toHaveBeenCalled();
    expect(mail.pendingDelete).toBeNull();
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

describe("the (uid, generation) pair is fixed before the first await", () => {
  const plain = (uid: number) => ({ uid, subject: "s", from: [], to: [], date: null, seen: true, flagged: false, answered: false, size: 0 }) as never;
  const setGeneration = (value: number) => ((mail as unknown as { listValidity: number | null }).listValidity = value);

  function seed() {
    vi.restoreAllMocks();
    mail.unified = false;
    mail.current = { accountId: "a", folder: "INBOX" };
    mail.messages = [plain(4), plain(5)];
    mail.total = 2;
    mail.selectedRows = [];
    mail.openUid = null;
    mail.pendingDelete = null;
    setGeneration(7);
    mail.folders = {
      a: [
        { path: "INBOX", name: "INBOX", delimiter: "/", role: null, selectable: true },
        { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true },
      ],
    };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(mail, "loadList").mockResolvedValue();
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
    vi.spyOn(toasts, "info").mockImplementation(() => 0);
  }

  it("a refresh into generation 8 while the refusal is in flight drops the prompt: never (4, 8)", async () => {
    seed();
    let refuse!: (e: string) => void;
    const del = vi.spyOn(api, "deleteMessages")
      .mockImplementationOnce(() => new Promise((_, reject) => { refuse = reject; }))
      .mockResolvedValue("deleted");
    const first = mail.deleteMessage(4);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    setGeneration(8); // same folder refreshed: other messages now own UID 4
    mail.messages = [plain(4)];
    refuse("confirm-permanent-delete");
    await first;
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
    expect(del.mock.calls.some((c) => c[4] === 8)).toBe(false);
  });

  it("a refresh after the refusal still retries with the generation captured at the start (7)", async () => {
    seed();
    const del = vi.spyOn(api, "deleteMessages").mockImplementation(async (_a, _f, _u, allow) => {
      if (!allow) throw "confirm-permanent-delete";
      return "deleted";
    });
    await mail.deleteMessage(4);
    expect(mail.pendingDelete).toEqual([4]);
    setGeneration(8);
    await mail.confirmDelete();
    expect(del).toHaveBeenLastCalledWith("a", "INBOX", [4], true, 7);
  });

  it("bulk: the same capture and drop rule", async () => {
    seed();
    let refuse!: (e: string) => void;
    const del = vi.spyOn(api, "deleteMessages")
      .mockImplementationOnce(() => new Promise((_, reject) => { refuse = reject; }))
      .mockResolvedValue("deleted");
    const first = mail.deleteRows([4, 5]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    setGeneration(8);
    refuse("confirm-permanent-delete");
    await first;
    expect(mail.pendingDelete).toBeNull();
    expect(del.mock.calls.some((c) => c[4] === 8)).toBe(false);
  });

  it("a refusal after a refresh without UID 4 neither re-inserts the old row nor prompts", async () => {
    seed();
    let refuse!: (e: string) => void;
    const del = vi.spyOn(api, "deleteMessages")
      .mockImplementationOnce(() => new Promise((_, reject) => { refuse = reject; }))
      .mockResolvedValue("deleted");
    const first = mail.deleteMessage(4);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    setGeneration(8);
    mail.messages = [plain(9)]; // the refreshed page has no UID 4
    refuse("confirm-permanent-delete");
    await first;
    expect(mail.messages.map((m) => m.uid)).toEqual([9]);
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
  });

  it("bulk: a failed delete after such a refresh does not re-insert old rows either", async () => {
    seed();
    let fail!: (e: string) => void;
    const del = vi.spyOn(api, "deleteMessages").mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }));
    const first = mail.deleteRows([4, 5]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    setGeneration(8);
    mail.messages = [plain(9)];
    fail("confirm-permanent-delete");
    await first;
    expect(mail.messages.map((m) => m.uid)).toEqual([9]);
    expect(mail.pendingDelete).toBeNull();
    // An ordinary failure is rolled back the same careful way.
    seed();
    const del2 = vi.spyOn(api, "deleteMessages").mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }));
    const second = mail.deleteRows([4, 5]);
    await vi.waitFor(() => expect(del2).toHaveBeenCalledTimes(1));
    setGeneration(8);
    mail.messages = [plain(9)];
    fail("Mail server error: boom");
    await second;
    expect(mail.messages.map((m) => m.uid)).toEqual([9]);
  });

  it("without a refresh the failed row is still put back", async () => {
    seed();
    vi.spyOn(api, "deleteMessages").mockRejectedValue("Mail server error: boom");
    await mail.deleteMessage(4);
    expect(mail.messages.map((m) => m.uid).sort()).toEqual([4, 5]);
  });

  it("entering and leaving folder search clears the prompt", async () => {
    seed();
    vi.spyOn(api, "deleteMessages").mockRejectedValue("confirm-permanent-delete");
    await mail.deleteMessage(4);
    expect(mail.pendingDelete).toEqual([4]);
    vi.spyOn(api, "searchMessages").mockResolvedValue({ messages: [], total: 0 } as never);
    await mail.search("x");
    await mail.clearSearch();
    expect(mail.pendingDelete).toBeNull();
  });
});

describe("unified views with rows of different generations", () => {
  const row = (uid: number, rowId: number, uidValidity: number) =>
    ({ accountId: "a", folder: "Trash", uid, rowId, uidValidity, subject: "s", from: [], to: [], date: null, seen: true, flagged: false, answered: false, size: 0 }) as never;

  function seed() {
    vi.restoreAllMocks();
    mail.unified = true;
    mail.current = null;
    mail.messages = [];
    mail.total = 0;
    mail.selectedRows = [];
    mail.openUid = null;
    mail.pendingDelete = null;
    mail.folders = { a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
    vi.spyOn(toasts, "info").mockImplementation(() => 0);
  }

  it("a failed move does not bring back UID 4 (gen 7) into a list that now shows the folder at gen 8", async () => {
    seed();
    mail.messages = [row(4, 104, 7)];
    let fail!: (e: Error) => void;
    vi.spyOn(api, "moveMessages").mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }));
    const move = mail.moveMessage(104, "INBOX");
    await vi.waitFor(() => expect(api.moveMessages).toHaveBeenCalledTimes(1));
    mail.messages = [row(9, 109, 8)]; // the search refreshed: gen 8, only UID 9
    fail(new Error("refused"));
    await move;
    expect(mail.messages.map((m) => m.uid)).toEqual([9]);

    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("deleted");
    mail.selectedRows = [109];
    mail.requestDelete();
    expect(mail.pendingDelete).toEqual([109]);
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledExactlyOnceWith("a", "Trash", [9], true, 8);
    expect(del.mock.calls.some((c) => (c[2] as number[]).includes(4) && c[4] === 8)).toBe(false);
  });

  it("a refresh that returns no rows of the folder leaves UID 4 absent when the pending move fails", async () => {
    seed();
    mail.messages = [row(4, 104, 7)];
    let fail!: (e: Error) => void;
    const move = vi.spyOn(api, "moveMessages").mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }));
    const moving = mail.moveMessage(104, "INBOX");
    await vi.waitFor(() => expect(move).toHaveBeenCalledTimes(1));
    // The unified search is run again and comes back empty: a real list replacement.
    vi.spyOn(api, "searchAll").mockResolvedValue({ messages: [], total: 0, failures: [] } as never);
    await mail.searchAll("x", {} as never, "all" as never);
    expect(mail.messages).toEqual([]);
    fail(new Error("refused"));
    await moving;
    expect(mail.messages).toEqual([]); // the stale gen-7 row is not put back
  });

  it("a failed delete after a real list replacement does not restore its row either", async () => {
    seed();
    mail.messages = [row(4, 104, 7)];
    let fail!: (e: Error) => void;
    const del = vi.spyOn(api, "deleteMessages").mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }));
    mail.unified = true;
    mail.folders = { a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    const deleting = mail.deleteRows([104]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    expect(del).toHaveBeenCalledWith("a", "Trash", [4], false, 7);
    vi.spyOn(api, "searchAll").mockResolvedValue({ messages: [], total: 0, failures: [] } as never);
    await mail.searchAll("x", {} as never, "all" as never);
    fail(new Error("Mail server error: boom"));
    await deleting;
    expect(mail.messages).toEqual([]);
  });

  it("rows of both generations in one selection are sent in their own calls, never (4, 8)", async () => {
    seed();
    mail.messages = [row(4, 104, 7), row(9, 109, 8)];
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("deleted");
    mail.selectedRows = [104, 109];
    mail.requestDelete();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledWith("a", "Trash", [4], true, 7);
    expect(del).toHaveBeenCalledWith("a", "Trash", [9], true, 8);
    expect(del.mock.calls.some((c) => (c[2] as number[]).includes(4) && c[4] === 8)).toBe(false);
  });
});
