// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { DRAG_THRESHOLD, movePress, press } from "./pointer-drag";
import { cachedRow, detailOf, keysOf, live, raw, ref, resetStore, typedError } from "./test-support";
import type { Account, Folder, MessageDetail } from "./types";
import MessageList from "./components/MessageList.svelte";

type ListPage = Awaited<ReturnType<typeof api.listMessages>>;

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const accountA = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;
const accountB = { id: "b", email: "bob@example.com", username: "bob@example.com", displayName: "Bob" } as Account;
const foldersA: Folder[] = [
  { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
  { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true },
];
const foldersB: Folder[] = [
  { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
  { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true },
];

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

beforeEach(() => {
  vi.restoreAllMocks();
  resetStore(mail);
  mail.accounts.items = [accountA, accountB];
  mail.accounts.folders = { a: foldersA, b: foldersB };
  vi.spyOn(mail, "refreshStatus").mockResolvedValue();
  vi.spyOn(toasts, "error").mockImplementation(() => 0);
  vi.spyOn(toasts, "success").mockImplementation(() => 0);
  vi.spyOn(toasts, "info").mockImplementation(() => 0);
});

afterEach(cleanup);

describe("T4 zero-lag interaction regressions", () => {
  it("B1a: deleting a cached index row while single-folder listMessages is in flight does not resurrect it", async () => {
    const row2 = cachedRow("a", "INBOX", 2, 1, { date: "2026-12-14T12:00:00Z" });
    const row1 = cachedRow("a", "INBOX", 1, 1, { date: "2026-12-14T10:00:00Z" });
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = [row2, row1];
    mail.list.total = 2;

    const listDef = deferred<ListPage>();
    const delDef = deferred<never>();
    vi.spyOn(api, "listMessages").mockReturnValue(listDef.promise);
    vi.spyOn(api, "deleteMessages").mockReturnValue(delDef.promise);

    const loadP = mail.loadList();
    const delP = mail.deleteRows([row2.id]);
    await vi.waitFor(() => expect(keysOf(mail.list.messages)).toEqual([row1.id]));
    expect(mail.list.total).toBe(1);

    listDef.resolve({
      folder: "INBOX",
      page: 0,
      pageSize: 50,
      uidValidity: 1,
      total: 2,
      messages: [raw(2, { date: "2026-12-14T12:00:00Z" }), raw(1, { date: "2026-12-14T10:00:00Z" })],
    });
    await loadP;

    expect(keysOf(mail.list.messages)).toEqual([row1.id]);
    expect(mail.list.total).toBe(1);

    delDef.resolve(undefined as never);
    await delP;
    expect(keysOf(mail.list.messages)).toEqual([row1.id]);
    expect(mail.list.total).toBe(1);
  });

  it("B1b: deleting a cached index row while unified 'all' listMessages is in flight does not resurrect it", async () => {
    const row2 = cachedRow("a", "INBOX", 2, 1, { date: "2026-12-14T12:00:00Z" });
    const row1 = cachedRow("a", "INBOX", 1, 1, { date: "2026-12-14T10:00:00Z" });
    mail.accounts.items = [accountA];
    mail.list.unified = true;
    mail.list.unifiedView = "all";
    mail.list.current = null;
    mail.list.messages = [row2, row1];
    mail.list.total = 2;

    const listDef = deferred<ListPage>();
    const delDef = deferred<never>();
    vi.spyOn(api, "listMessages").mockReturnValue(listDef.promise);
    vi.spyOn(api, "deleteMessages").mockReturnValue(delDef.promise);

    const loadP = mail.loadList();
    const delP = mail.deleteRows([row2.id]);
    await vi.waitFor(() => expect(keysOf(mail.list.messages)).toEqual([row1.id]));
    expect(mail.list.total).toBe(1);

    listDef.resolve({
      folder: "INBOX",
      page: 0,
      pageSize: 50,
      uidValidity: 1,
      total: 2,
      messages: [raw(2, { date: "2026-12-14T12:00:00Z" }), raw(1, { date: "2026-12-14T10:00:00Z" })],
    });
    await loadP;

    expect(keysOf(mail.list.messages)).toEqual([row1.id]);
    expect(mail.list.total).toBe(1);

    delDef.resolve(undefined as never);
    await delP;
    expect(keysOf(mail.list.messages)).toEqual([row1.id]);
    expect(mail.list.total).toBe(1);
  });

  it("B2: opening an unread cached index row while listMessages is in flight keeps seen === true after getMessage resolves", async () => {
    const row1 = cachedRow("a", "INBOX", 1, 1, { seen: false });
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = [row1];
    mail.list.total = 1;

    const listDef = deferred<ListPage>();
    const msgDef = deferred<MessageDetail>();
    vi.spyOn(api, "listMessages").mockReturnValue(listDef.promise);
    vi.spyOn(api, "getMessage").mockReturnValue(msgDef.promise);

    const loadP = mail.loadList();
    const openP = mail.open(row1.id);
    expect(mail.list.find(row1.id)?.seen).toBe(true);

    listDef.resolve({ folder: "INBOX", page: 0, pageSize: 50, uidValidity: 1, total: 1, messages: [raw(1, { seen: false })] });
    await loadP;

    msgDef.resolve(detailOf(ref("a", "INBOX", 1, 1)));
    await openP;

    expect(mail.list.find(row1.id)?.seen).toBe(true);
  });

  it("B3: multi-account deleteGroups rollback in unified 'unseen' preserves byNewest order and MessageList renders without each_key_duplicate", async () => {
    const a2 = live("a", "INBOX", 2, 1, { date: "2026-12-14T12:00:00Z", seen: false });
    const b2 = live("b", "INBOX", 2, 1, { date: "2026-12-14T10:00:00Z", seen: false });
    const a1 = live("a", "INBOX", 1, 1, { date: "2026-12-13T12:00:00Z", seen: false });
    const b1 = live("b", "INBOX", 1, 1, { date: "2026-12-13T10:00:00Z", seen: false });
    mail.list.unified = true;
    mail.list.unifiedView = "unseen";
    mail.list.current = null;
    mail.list.unifiedAccounts.clear();
    mail.list.messages = [a2, b2, a1, b1];
    mail.list.total = 4;

    vi.spyOn(api, "deleteMessages").mockRejectedValue(typedError("refused"));

    await mail.deleteRows([a2.id, b2.id, a1.id, b1.id]);

    expect(keysOf(mail.list.messages)).toEqual([a2.id, b2.id, a1.id, b1.id]);
    expect(() => render(MessageList)).not.toThrow();
  });

  it("B4: two parallel groups without loaded folders hitting special_folder_missing prompt sequentially and both succeed", async () => {
    const rowA = live("a", "INBOX", 1, 1, { date: "2026-12-14T12:00:00Z" });
    const rowB = live("b", "INBOX", 1, 1, { date: "2026-12-14T10:00:00Z" });
    mail.accounts.folders = {};
    mail.list.unified = true;
    mail.list.unifiedView = "all";
    mail.list.current = null;
    mail.list.messages = [rowA, rowB];
    mail.list.total = 2;

    const attempts = new Map<string, number>();
    const del = vi.spyOn(api, "deleteMessages").mockImplementation(async (refs) => {
      const id = refs[0].accountId;
      const count = (attempts.get(id) ?? 0) + 1;
      attempts.set(id, count);
      if (count === 1) throw typedError("special_folder_missing", "missing", "trash");
      return undefined as never;
    });

    const delP = mail.deleteRows([rowA.id, rowB.id]);

    await vi.waitFor(() => expect(mail.ui.specialDialog).not.toBeNull());
    const firstAccount = mail.ui.specialDialog!.accountId;
    expect(["a", "b"]).toContain(firstAccount);
    expect(toasts.info).not.toHaveBeenCalledWith("mail.actions.deleteCancelled");
    mail.closeSpecialFolders(true);

    await vi.waitFor(() => expect(mail.ui.specialDialog).not.toBeNull());
    const secondAccount = mail.ui.specialDialog!.accountId;
    expect(secondAccount).not.toBe(firstAccount);
    mail.closeSpecialFolders(true);

    await delP;
    expect(del).toHaveBeenCalledTimes(4);
    expect(mail.list.messages).toEqual([]);
    expect(toasts.info).not.toHaveBeenCalledWith("mail.actions.deleteCancelled");
  });

  it("UI/safety invariants: DRAG_THRESHOLD === 12, row has no tabindex while ArrowDown updates aria-activedescendant, and startCompose('replyAll') waits for detail", async () => {
    expect(DRAG_THRESHOLD).toBe(12);
    const p = press(1, 0, 0);
    expect(movePress(p, 1, 11.9, 0)).toBe("armed");
    expect(movePress(p, 1, 12, 0)).toBe("started");

    const row1 = live("a", "INBOX", 1, 1, { subject: "One" });
    const row2 = live("a", "INBOX", 2, 1, { subject: "Two" });
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = [row2, row1];
    mail.list.total = 2;
    mail.selection.cursorKey = row2.id;

    render(MessageList);
    const grid = screen.getByRole("grid");
    const rows = screen.getAllByRole("row");
    for (const row of rows) expect(row.getAttribute("tabindex")).toBeNull();

    const beforeActive = grid.getAttribute("aria-activedescendant");
    await fireEvent.keyDown(grid, { key: "ArrowDown" });
    const afterActive = grid.getAttribute("aria-activedescendant");
    expect(afterActive).toBeTruthy();
    expect(afterActive).not.toBe(beforeActive);

    mail.reader.openKey = row2.id;
    mail.reader.openRef = ref("a", "INBOX", 2, 1);
    mail.reader.detail = null;
    mail.startCompose("replyAll");
    expect(mail.composer.draft).toBeNull();
    expect(mail.composer.inlineOpen).toBe(false);

    mail.reader.detail = detailOf(ref("a", "INBOX", 2, 1));
    mail.startCompose("replyAll");
    expect(mail.composer.inlineOpen).toBe(true);
    expect(mail.composer.draft?.mode).toBe("replyAll");
  });

  it("B1c: failed delete after in-flight single-folder listMessages filtered pendingDeletes rolls back the live row and total", async () => {
    const row2 = cachedRow("a", "INBOX", 2, 1, { date: "2026-12-14T12:00:00Z" });
    const row1 = cachedRow("a", "INBOX", 1, 1, { date: "2026-12-14T10:00:00Z" });
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = [row2, row1];
    mail.list.total = 2;

    const listDef = deferred<ListPage>();
    const delDef = deferred<never>();
    vi.spyOn(api, "listMessages").mockReturnValue(listDef.promise);
    vi.spyOn(api, "deleteMessages").mockReturnValue(delDef.promise);

    const loadP = mail.loadList();
    const delP = mail.deleteRows([row2.id]);
    await vi.waitFor(() => expect(keysOf(mail.list.messages)).toEqual([row1.id]));

    listDef.resolve({
      folder: "INBOX",
      page: 0,
      pageSize: 50,
      uidValidity: 1,
      total: 2,
      messages: [raw(2, { date: "2026-12-14T12:00:00Z" }), raw(1, { date: "2026-12-14T10:00:00Z" })],
    });
    await loadP;

    delDef.reject(typedError("refused"));
    await delP;

    expect(keysOf(mail.list.messages)).toEqual([row2.id, row1.id]);
    expect(mail.list.displayOnly).toBe(false);
    expect(mail.list.total).toBe(2);
  });

  it("B1d: failed delete after in-flight unified 'all' listMessages filtered pendingDeletes rolls back the live row and total", async () => {
    const row2 = cachedRow("a", "INBOX", 2, 1, { date: "2026-12-14T12:00:00Z" });
    const row1 = cachedRow("a", "INBOX", 1, 1, { date: "2026-12-14T10:00:00Z" });
    mail.accounts.items = [accountA];
    mail.list.unified = true;
    mail.list.unifiedView = "all";
    mail.list.current = null;
    mail.list.messages = [row2, row1];
    mail.list.total = 2;

    const listDef = deferred<ListPage>();
    const delDef = deferred<never>();
    vi.spyOn(api, "listMessages").mockReturnValue(listDef.promise);
    vi.spyOn(api, "deleteMessages").mockReturnValue(delDef.promise);

    const loadP = mail.loadList();
    const delP = mail.deleteRows([row2.id]);
    await vi.waitFor(() => expect(keysOf(mail.list.messages)).toEqual([row1.id]));

    listDef.resolve({
      folder: "INBOX",
      page: 0,
      pageSize: 50,
      uidValidity: 1,
      total: 2,
      messages: [raw(2, { date: "2026-12-14T12:00:00Z" }), raw(1, { date: "2026-12-14T10:00:00Z" })],
    });
    await loadP;

    delDef.reject(typedError("refused"));
    await delP;

    expect(keysOf(mail.list.messages)).toEqual([row2.id, row1.id]);
    expect(mail.list.displayOnly).toBe(false);
    expect(mail.list.total).toBe(2);
  });
});
