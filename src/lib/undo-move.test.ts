import { describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { executeUndoEntry, UNDO_MOVE_CAP, UndoMoveStack, type UndoMoveEntry } from "./undo-move";
import { keysOf, live, ref, resetStore, select } from "./test-support";
import type { Folder, FolderRole } from "./types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const folder = (path: string, role: FolderRole | null = null): Folder => ({
  path,
  name: path,
  delimiter: "/",
  role,
  selectable: true,
});

const entry = (id: number, accounts: string[] = ["a"]): UndoMoveEntry => ({
  ids: [id],
  accounts,
  folders: [{ accountId: accounts[0], folder: "INBOX" }],
});

describe("UndoMoveStack", () => {
  it("keeps at most UNDO_MOVE_CAP (10) entries and drops the oldest", () => {
    const stack = new UndoMoveStack();
    for (let i = 1; i <= UNDO_MOVE_CAP + 2; i++) {
      stack.push(entry(i));
    }
    expect(stack.size).toBe(UNDO_MOVE_CAP);
    expect(stack.takeById(1)).toBeNull();
    expect(stack.takeById(2)).toBeNull();
    expect(stack.peek()?.ids).toEqual([UNDO_MOVE_CAP + 2]);
    expect(stack.pop()?.ids).toEqual([UNDO_MOVE_CAP + 2]);
    expect(stack.takeById(3)?.ids).toEqual([3]);
  });

  it("ignores empty or non-positive ids", () => {
    const stack = new UndoMoveStack();
    expect(stack.push({ ids: [], accounts: ["a"], folders: [] })).toBeNull();
    expect(stack.push({ ids: [0, -1], accounts: ["a"], folders: [] })).toBeNull();
    expect(stack.size).toBe(0);
  });

  it("taking an unknown id or popping an empty stack is a no-op", async () => {
    const stack = new UndoMoveStack();
    const run = vi.fn();
    expect(stack.pop()).toBeNull();
    expect(stack.takeById(999)).toBeNull();
    expect(await executeUndoEntry(stack.takeById(999), run)).toBeNull();
    expect(run).not.toHaveBeenCalled();
  });

  it("clears only entries touching a removed account", () => {
    const stack = new UndoMoveStack();
    stack.push(entry(1, ["a"]));
    stack.push(entry(2, ["a", "b"]));
    stack.push(entry(3, ["b"]));
    stack.clearAccount("a");
    expect(stack.size).toBe(1);
    expect(stack.pop()?.ids).toEqual([3]);
  });

  it("aggregates multi-group undo outcomes in reverse order", async () => {
    const order: number[] = [];
    const out = await executeUndoEntry(
      { ids: [10, 11], accounts: ["a", "b"], folders: [] },
      async (id) => {
        order.push(id);
        return id === 11 ? { restored: 2, skipped: 0 } : { restored: 1, skipped: 1 };
      },
    );
    expect(order).toEqual([11, 10]);
    expect(out).toEqual({ restored: 3, skipped: 1 });
  });
});

describe("undo move toast and store actions", () => {
  let k: string[] = [];

  function seed(folderName = "INBOX") {
    vi.restoreAllMocks();
    resetStore(mail);
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: folderName };
    mail.list.messages = [live("a", folderName, 1, 7), live("a", folderName, 2, 7)];
    k = keysOf(mail.list.messages);
    mail.list.total = 2;
    mail.accounts.items = [{ id: "a", email: "a@example.com" }] as typeof mail.accounts.items;
    mail.accounts.folders = {
      a: [
        folder("INBOX", "inbox"),
        folder("Archive", "archive"),
        folder("Junk", "junk"),
        folder("Trash", "trash"),
      ],
    };
    vi.spyOn(mail, "refreshStatus").mockResolvedValue();
    vi.spyOn(mail, "loadList").mockResolvedValue();
    vi.spyOn(toasts, "success").mockImplementation(() => 0);
    vi.spyOn(toasts, "info").mockImplementation(() => 0);
    vi.spyOn(toasts, "error").mockImplementation(() => 0);
  }

  it("shows Undo action in toast only when moveMessages returns an undo id, and clicking Undo calls undoMove", async () => {
    seed();
    const offer = vi.spyOn(toasts, "offer").mockImplementation(() => 1);
    vi.spyOn(api, "moveMessages").mockResolvedValue(42);
    const undo = vi.spyOn(api, "undoMove").mockResolvedValue({ restored: 1, skipped: 0 });

    await mail.moveSelected("a", "Archive", [k[0]]);

    expect(offer).toHaveBeenCalledTimes(1);
    const [message, action] = offer.mock.calls[0];
    expect(message).toContain("Archive");
    expect(action.label).toBe("Undo");

    // Clicking Undo invokes api.undoMove(42) and refreshes the list.
    action.run();
    await vi.waitFor(() => expect(toasts.success).toHaveBeenCalledWith("Message put back"));
    expect(undo).toHaveBeenCalledExactlyOnceWith(42);
    expect(mail.loadList).toHaveBeenCalled();

    // Second undo attempt (e.g. Ctrl+Z) is a no-op once consumed.
    await mail.undoLastMove();
    expect(undo).toHaveBeenCalledTimes(1);
  });

  it("shows plain success toast with no Undo button when moveMessages returns null (no UIDPLUS)", async () => {
    seed();
    const offer = vi.spyOn(toasts, "offer").mockImplementation(() => 1);
    vi.spyOn(api, "moveMessages").mockResolvedValue(null);

    await mail.moveSelected("a", "Archive", [k[0]]);

    expect(offer).not.toHaveBeenCalled();
    expect(toasts.success).toHaveBeenCalledTimes(1);
  });

  it("records undo for delete to Trash and lets Ctrl+Z (undoLastMove) undo it", async () => {
    seed();
    const offer = vi.spyOn(toasts, "offer").mockImplementation(() => 1);
    vi.spyOn(api, "deleteMessages").mockResolvedValue({ outcome: "trashed", undo: 7 });
    const undo = vi.spyOn(api, "undoMove").mockResolvedValue({ restored: 2, skipped: 0 });

    select(mail, k);
    await mail.requestDelete();

    expect(offer).toHaveBeenCalledTimes(1);
    await mail.undoLastMove();
    expect(undo).toHaveBeenCalledExactlyOnceWith(7);
    expect(toasts.success).toHaveBeenCalledWith("2 messages put back");
  });

  it("never shows Undo for a permanent delete in Trash", async () => {
    seed("Trash");
    const offer = vi.spyOn(toasts, "offer").mockImplementation(() => 1);
    vi.spyOn(api, "deleteMessages").mockResolvedValue({ outcome: "deleted" });
    const undo = vi.spyOn(api, "undoMove").mockResolvedValue({ restored: 0, skipped: 0 });

    await mail.requestDelete([k[0]]);
    await mail.confirmDelete();

    expect(offer).not.toHaveBeenCalled();
    expect(toasts.success).toHaveBeenCalledTimes(1);
    await mail.undoLastMove();
    expect(undo).not.toHaveBeenCalled();
  });

  it("shows Undo for reportSpam when backend returns an undo id", async () => {
    seed();
    const offer = vi.spyOn(toasts, "offer").mockImplementation(() => 1);
    vi.spyOn(api, "reportSpam").mockResolvedValue(15);

    await mail.reportSpam(true, [k[0]]);

    expect(offer).toHaveBeenCalledTimes(1);
    expect(offer.mock.calls[0][1].label).toBe("Undo");
  });

  it("reports FolderChanged refusal clearly without crashing", async () => {
    seed();
    vi.spyOn(toasts, "offer").mockImplementation(() => 1);
    vi.spyOn(api, "moveMessages").mockResolvedValue(99);
    vi.spyOn(api, "undoMove").mockResolvedValue({ restored: 0, skipped: 0, refused: "folderChanged" });

    await mail.moveSelected("a", "Archive", [k[0]]);
    await mail.undoLastMove();

    expect(toasts.error).toHaveBeenCalledWith("The folder changed; the move cannot be undone safely.");
  });

  it("reports skipped messages when some destination UIDs were already moved", async () => {
    seed();
    vi.spyOn(toasts, "offer").mockImplementation(() => 1);
    vi.spyOn(api, "moveMessages").mockResolvedValue(88);
    vi.spyOn(api, "undoMove").mockResolvedValue({ restored: 1, skipped: 2 });

    await mail.moveSelected("a", "Archive", [k[0], k[1]]);
    await mail.undoLastMove();

    expect(toasts.info).toHaveBeenCalledWith("1 message put back; 2 already moved");
  });

  it("passes exact MessageRef on move and never sends UIDs to undoMove", async () => {
    seed();
    vi.spyOn(toasts, "offer").mockImplementation(() => 1);
    const move = vi.spyOn(api, "moveMessages").mockResolvedValue(5);
    const undo = vi.spyOn(api, "undoMove").mockResolvedValue({ restored: 1, skipped: 0 });

    await mail.moveSelected("a", "Archive", [k[0]]);
    expect(move).toHaveBeenCalledWith([ref("a", "INBOX", 1, 7)], "Archive");
    await mail.undoLastMove();
    expect(undo).toHaveBeenCalledExactlyOnceWith(5);
  });
});
