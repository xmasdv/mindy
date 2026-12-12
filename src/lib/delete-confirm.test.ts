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
import { errorKind } from "./errors";
import { replaceRows } from "./mail/list";
import { select, keysOf, live, ref, resetStore, typedError } from "./test-support";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const seen = (m: ReturnType<typeof live>) => ({ ...m, seen: true });

describe("a single permanent delete asks first", () => {
  let k: string[] = [];
  function seed() {
    vi.restoreAllMocks();
    resetStore(mail);
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [seen(live("a", "Trash", 1, 9)), seen(live("a", "Trash", 2, 9))];
    k = keysOf(mail.list.messages);
    mail.list.total = 2;
    mail.accounts.folders = { a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
  }

  it("shows the dialog, calls nothing, and cancel leaves the message", async () => {
    seed();
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("deleted");
    await mail.requestDelete([k[0]]);
    expect(mail.pendingDelete).toEqual([k[0]]);
    expect(del).not.toHaveBeenCalled();
    mail.cancelDelete();
    expect(mail.pendingDelete).toBeNull();
    expect(mail.list.messages).toHaveLength(2);
    expect(del).not.toHaveBeenCalled();
  });

  it("confirming deletes and the toast follows the backend's answer", async () => {
    seed();
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("trashed");
    await mail.requestDelete([k[0]]);
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "Trash", 1, 9)], true);
    expect(toasts.success).toHaveBeenCalledWith("Moved to Trash");
  });
});

describe("the backend decides when a delete is permanent", () => {
  let k: string[] = [];
  function seed() {
    vi.restoreAllMocks();
    resetStore(mail);
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [seen(live("a", "Work", 1, 9)), seen(live("a", "Work", 2, 9))];
    k = keysOf(mail.list.messages);
    mail.list.total = 2;
    // No Trash known yet: the user is asked and picks the very folder the messages are in.
    mail.accounts.folders = { a: [{ path: "Work", name: "Work", delimiter: "/", role: null, selectable: true }] };
    vi.spyOn(mail, "ensureRole").mockImplementation(async () => {
      mail.accounts.folders = { a: [{ path: "Work", name: "Work", delimiter: "/", role: "trash", selectable: true }] };
      return true;
    });
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
    vi.spyOn(toasts, "info").mockImplementation(() => 0);
    return vi.spyOn(api, "deleteMessages").mockImplementation(async (_refs, allow) => {
      if (!allow) throw typedError("confirm_permanent_delete");
      return "deleted";
    });
  }

  it("recognises the typed refusal", () => {
    expect(errorKind(typedError("confirm_permanent_delete"))).toBe("confirm_permanent_delete");
    expect(errorKind({ kind: "confirm_permanent_delete" })).toBe("confirm_permanent_delete");
    expect(errorKind(typedError("refused"))).toBe("refused");
  });

  it("single: source chosen as Trash mid-delete asks, cancel makes no second call", async () => {
    const del = seed();
    await mail.requestDelete([k[0]]);
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([k[0]]));
    expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "Work", 1, 9)], false);
    expect(keysOf(mail.list.messages)).toEqual(k);
    mail.cancelDelete();
    await Promise.resolve();
    expect(del).toHaveBeenCalledTimes(1);
    expect(toasts.error).not.toHaveBeenCalled();
  });

  it("single: confirming calls again with permission", async () => {
    const del = seed();
    await mail.requestDelete([k[0]]);
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([k[0]]));
    await mail.confirmDelete();
    expect(del).toHaveBeenLastCalledWith([ref("a", "Work", 1, 9)], true);
    expect(keysOf(mail.list.messages)).toEqual([k[1]]);
  });

  it("bulk: same flow, cancel makes no second call and keeps every message", async () => {
    const del = seed();
    select(mail, [...k]);
    await mail.requestDelete();
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual(k));
    expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "Work", 1, 9), ref("a", "Work", 2, 9)], false);
    expect(keysOf(mail.list.messages)).toEqual(k);
    mail.cancelDelete();
    await Promise.resolve();
    expect(del).toHaveBeenCalledTimes(1);
    expect(toasts.success).not.toHaveBeenCalled();
  });

  it("bulk: confirming calls again with permission", async () => {
    const del = seed();
    select(mail, [...k]);
    await mail.requestDelete();
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual(k));
    await mail.confirmDelete();
    expect(del).toHaveBeenLastCalledWith([ref("a", "Work", 1, 9), ref("a", "Work", 2, 9)], true);
    expect(mail.list.messages).toHaveLength(0);
  });

  it("without a known folder generation nothing is sent at all, and the list is refreshed", async () => {
    const del = seed();
    const load = vi.spyOn(mail, "loadList").mockResolvedValue();
    mail.list.messages = [seen(live("a", "Work", 1, null))];
    await mail.requestDelete([rowKeyOf(mail.list.messages[0])]);
    await vi.waitFor(() => expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining("nothing was changed")));
    expect(del).not.toHaveBeenCalled();
    expect(load).toHaveBeenCalled();
    expect(mail.pendingDelete).toBeNull();
    expect(mail.list.messages).toHaveLength(1);
  });

  it("a validity mismatch from the server keeps the message and refreshes the list", async () => {
    const del = seed();
    const load = vi.spyOn(mail, "loadList").mockResolvedValue();
    del.mockImplementation(async (_refs, allow) => {
      if (!allow) throw typedError("confirm_permanent_delete");
      throw typedError("stale_folder");
    });
    await mail.requestDelete([k[0]]);
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([k[0]]));
    await mail.confirmDelete();
    expect(mail.pendingDelete).toBeNull();
    expect(load).toHaveBeenCalled();
    expect(keysOf(mail.list.messages)).toEqual(k);
  });

  it("navigating away clears the prompt for good, not just hides it", async () => {
    const del = seed();
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "Work" };
    await mail.requestDelete([k[0]]);
    await vi.waitFor(() => expect(mail.pendingDelete).toEqual([k[0]]));
    vi.spyOn(mail, "loadList").mockResolvedValue();
    await mail.selectFolder("a", "Other");
    mail.list.current = { accountId: "a", folder: "Work" }; // back to the origin
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
  });
});

import { rowKey as rowKeyOf, uidOfRow } from "./test-support";

describe("the ref is fixed before the first await", () => {
  let k4 = "";
  let k5 = "";
  const inbox = (uid: number, validity: number) => seen(live("a", "INBOX", uid, validity));

  function seed() {
    vi.restoreAllMocks();
    resetStore(mail);
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = [inbox(4, 7), inbox(5, 7)];
    [k4, k5] = keysOf(mail.list.messages);
    mail.list.total = 2;
    mail.list.listValidity = 7;
    mail.accounts.folders = {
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
  const sentGeneration8 = (del: { mock: { calls: unknown[][] } }) => del.mock.calls.some((c) => (c[0] as { uidValidity: number }[]).some((r) => r.uidValidity === 8));

  it("a refresh into generation 8 while the refusal is in flight drops the prompt: never (4, 8)", async () => {
    seed();
    let refuse!: (e: Error) => void;
    const del = vi.spyOn(api, "deleteMessages")
      .mockImplementationOnce(() => new Promise((_, reject) => { refuse = reject; }))
      .mockResolvedValue("deleted");
    const first = mail.deleteRows([k4]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    replaceRows(mail, [inbox(4, 8)]); // same folder refreshed: other messages now own UID 4
    refuse(typedError("confirm_permanent_delete"));
    await first;
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
    expect(sentGeneration8(del)).toBe(false);
  });

  it("a refresh of the same generation after the refusal keeps the prompt and retries with the ref captured at the start (7)", async () => {
    seed();
    const del = vi.spyOn(api, "deleteMessages").mockImplementation(async (_refs, allow) => {
      if (!allow) throw typedError("confirm_permanent_delete");
      return "deleted";
    });
    await mail.deleteRows([k4]);
    expect(mail.pendingDelete).toEqual([k4]);
    replaceRows(mail, [inbox(5, 7), inbox(4, 7)]);
    expect(mail.pendingDelete).toEqual([k4]);
    await mail.confirmDelete();
    expect(del).toHaveBeenLastCalledWith([ref("a", "INBOX", 4, 7)], true);
  });

  it("a refresh into generation 8 after the refusal drops the prompt", async () => {
    seed();
    const del = vi.spyOn(api, "deleteMessages").mockRejectedValue(typedError("confirm_permanent_delete"));
    await mail.deleteRows([k4]);
    expect(mail.pendingDelete).toEqual([k4]);
    replaceRows(mail, [inbox(4, 8)]);
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
  });

  it("bulk: the same capture and drop rule", async () => {
    seed();
    let refuse!: (e: Error) => void;
    const del = vi.spyOn(api, "deleteMessages")
      .mockImplementationOnce(() => new Promise((_, reject) => { refuse = reject; }))
      .mockResolvedValue("deleted");
    const first = mail.deleteRows([k4, k5]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    replaceRows(mail, [inbox(4, 8), inbox(5, 8)]);
    refuse(typedError("confirm_permanent_delete"));
    await first;
    expect(mail.pendingDelete).toBeNull();
    expect(sentGeneration8(del)).toBe(false);
  });

  it("a refusal after a refresh without UID 4 neither re-inserts the old row nor prompts", async () => {
    seed();
    let refuse!: (e: Error) => void;
    const del = vi.spyOn(api, "deleteMessages")
      .mockImplementationOnce(() => new Promise((_, reject) => { refuse = reject; }))
      .mockResolvedValue("deleted");
    const first = mail.deleteRows([k4]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    replaceRows(mail, [inbox(9, 8)]); // the refreshed page has no UID 4
    refuse(typedError("confirm_permanent_delete"));
    await first;
    expect(mail.list.messages.map((m) => uidOfRow(m))).toEqual([9]);
    expect(mail.pendingDelete).toBeNull();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledTimes(1);
  });

  it("bulk: a failed delete after such a refresh does not re-insert old rows either", async () => {
    seed();
    let fail!: (e: Error) => void;
    const del = vi.spyOn(api, "deleteMessages").mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }));
    const first = mail.deleteRows([k4, k5]);
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    replaceRows(mail, [inbox(9, 8)]);
    fail(typedError("confirm_permanent_delete"));
    await first;
    expect(mail.list.messages.map((m) => uidOfRow(m))).toEqual([9]);
    expect(mail.pendingDelete).toBeNull();
    // An ordinary failure is rolled back the same careful way.
    seed();
    const del2 = vi.spyOn(api, "deleteMessages").mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }));
    const second = mail.deleteRows([k4, k5]);
    await vi.waitFor(() => expect(del2).toHaveBeenCalledTimes(1));
    replaceRows(mail, [inbox(9, 8)]);
    fail(typedError("refused"));
    await second;
    expect(mail.list.messages.map((m) => uidOfRow(m))).toEqual([9]);
  });

  it("without a refresh the failed row is still put back", async () => {
    seed();
    vi.spyOn(api, "deleteMessages").mockRejectedValue(typedError("refused"));
    await mail.deleteRows([k4]);
    expect(mail.list.messages.map((m) => uidOfRow(m)).sort()).toEqual([4, 5]);
  });

  it("entering and leaving folder search clears the prompt", async () => {
    seed();
    vi.spyOn(api, "deleteMessages").mockRejectedValue(typedError("confirm_permanent_delete"));
    await mail.deleteRows([k4]);
    expect(mail.pendingDelete).toEqual([k4]);
    vi.spyOn(api, "searchMessages").mockResolvedValue({ messages: [], total: 0 } as never);
    await mail.search("x");
    expect(mail.pendingDelete).toBeNull();
    await mail.clearSearch();
    expect(mail.pendingDelete).toBeNull();
  });
});

describe("unified views with rows of different generations", () => {
  const row = (uid: number, validity: number) => seen(live("a", "Trash", uid, validity));

  function seed() {
    vi.restoreAllMocks();
    resetStore(mail);
    mail.list.unified = true;
    mail.list.current = null;
    mail.accounts.folders = {
      a: [
        { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true },
        { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
      ],
    };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
    vi.spyOn(toasts, "info").mockImplementation(() => 0);
  }

  it("a failed move does not bring back UID 4 (gen 7) into a list that now shows the folder at gen 8", async () => {
    seed();
    mail.list.messages = [row(4, 7)];
    const k4 = keysOf(mail.list.messages)[0];
    let fail!: (e: Error) => void;
    vi.spyOn(api, "moveMessages").mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }));
    const move = mail.moveSelected("a", "INBOX", [k4]);
    await vi.waitFor(() => expect(api.moveMessages).toHaveBeenCalledTimes(1));
    replaceRows(mail, [row(9, 8)]); // the search refreshed: gen 8, only UID 9
    fail(typedError("refused"));
    await move;
    expect(mail.list.messages.map((m) => uidOfRow(m))).toEqual([9]);

    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("deleted");
    select(mail, keysOf(mail.list.messages));
    await mail.requestDelete();
    expect(mail.pendingDelete).toEqual([...mail.selection.selected]);
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledExactlyOnceWith([ref("a", "Trash", 9, 8)], true);
  });

  it("a refresh that returns no rows of the folder leaves UID 4 absent when the pending move fails", async () => {
    seed();
    mail.list.messages = [row(4, 7)];
    let fail!: (e: Error) => void;
    const move = vi.spyOn(api, "moveMessages").mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }));
    const moving = mail.moveSelected("a", "INBOX", keysOf(mail.list.messages));
    await vi.waitFor(() => expect(move).toHaveBeenCalledTimes(1));
    // The unified search is run again and comes back empty: a real list replacement.
    vi.spyOn(api, "searchAll").mockResolvedValue({ messages: [], total: 0, failures: [] } as never);
    await mail.searchAll("x", {} as never, "all" as never);
    expect(mail.list.messages).toEqual([]);
    fail(typedError("refused"));
    await moving;
    expect(mail.list.messages).toEqual([]); // the stale gen-7 row is not put back
  });

  it("a failed delete after a real list replacement does not restore its row either", async () => {
    seed();
    mail.list.messages = [row(4, 7)];
    let fail!: (e: Error) => void;
    const del = vi.spyOn(api, "deleteMessages").mockImplementationOnce(() => new Promise((_, reject) => { fail = reject; }));
    const deleting = mail.deleteRows(keysOf(mail.list.messages));
    await vi.waitFor(() => expect(del).toHaveBeenCalledTimes(1));
    expect(del).toHaveBeenCalledWith([ref("a", "Trash", 4, 7)], false);
    vi.spyOn(api, "searchAll").mockResolvedValue({ messages: [], total: 0, failures: [] } as never);
    await mail.searchAll("x", {} as never, "all" as never);
    fail(typedError("refused"));
    await deleting;
    expect(mail.list.messages).toEqual([]);
  });

  it("rows of both generations in one selection are sent in their own calls, never (4, 8)", async () => {
    seed();
    mail.list.messages = [row(4, 7), row(9, 8)];
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("deleted");
    select(mail, keysOf(mail.list.messages));
    await mail.requestDelete();
    await mail.confirmDelete();
    expect(del).toHaveBeenCalledWith([ref("a", "Trash", 4, 7)], true);
    expect(del).toHaveBeenCalledWith([ref("a", "Trash", 9, 8)], true);
    expect(del.mock.calls.some((c) => c[0].some((r) => r.uid === 4 && r.uidValidity === 8))).toBe(false);
  });
});
