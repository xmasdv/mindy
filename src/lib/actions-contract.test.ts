// The S23 contract on the interface side: one optimistic step (stale_folder once, for every action), toggle read on a
// selection, \Answered only when the server stored it, batch untrust, mark-folder-read by name, explicit menu state.
// Spanish is the main language of these paths, so each runs in es-419 (and English where wording is not the point).
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { emptyDraft, type ComposeDraft } from "./format";
import type { Account, Folder, FolderRole } from "./types";
import { cachedRow, live, ref, refOfRow, resetStore, select, typedError } from "./test-support";

const locale = vi.hoisted(() => ({ value: "es-419" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string, es: string) => (locale.value === "en" ? en : es),
  currentLocale: () => locale.value,
}));

const folders = (role: FolderRole | null = null): Folder[] => [
  { path: "INBOX", name: "INBOX", delimiter: "/", role: role ?? "inbox", selectable: true },
  { path: "Junk", name: "Junk", delimiter: "/", role: "junk", selectable: true },
  { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true },
];

beforeEach(() => {
  vi.restoreAllMocks();
  locale.value = "es-419";
  resetStore(mail);
  mail.list.unified = false;
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.accounts.items = [];
  mail.accounts.folders = { a: folders(), b: folders() };
  mail.accounts.foldersError = {};
  mail.list.messages = [live("a", "INBOX", 1, 5, { seen: true }), live("a", "INBOX", 2, 5, { seen: false })];
  mail.list.total = 2;
  vi.spyOn(mail, "refreshStatus").mockResolvedValue();
  vi.spyOn(toasts, "error").mockImplementation(() => 0);
  vi.spyOn(toasts, "info").mockImplementation(() => 0);
  vi.spyOn(toasts, "success").mockImplementation(() => 0);
});

describe("a stale folder is handled once, in the optimistic step, for every action", () => {
  const stale = () => typedError("stale_folder", "The folder changed");
  const ES = "La carpeta cambió en el servidor. Actualiza la lista e inténtalo de nuevo.";

  it("flag: undoes the change, reloads the list and words the refusal in Spanish", async () => {
    const load = vi.spyOn(mail, "loadList").mockResolvedValue();
    vi.spyOn(api, "setFlag").mockRejectedValue(stale());
    await mail.setFlagged([mail.list.messages[0].id], true);
    expect(mail.list.messages[0].flagged).toBe(false);
    expect(load).toHaveBeenCalledOnce();
    expect(toasts.error).toHaveBeenCalledWith(`No se pudo destacar mensajes: ${ES}`);
  });

  it("spam, move and delete reload the list too (and each keeps its own Spanish message)", async () => {
    const load = vi.spyOn(mail, "loadList").mockResolvedValue();
    const id = mail.list.messages[0].id;
    vi.spyOn(api, "reportSpam").mockRejectedValue(stale());
    await mail.reportSpam(true, [id]);
    expect(load).toHaveBeenCalledTimes(1);
    vi.spyOn(api, "moveMessages").mockRejectedValue(stale());
    await mail.moveSelected("a", "Junk", [id]);
    expect(load).toHaveBeenCalledTimes(2);
    vi.spyOn(api, "deleteMessages").mockRejectedValue(stale());
    await mail.deleteRows([id]);
    expect(load).toHaveBeenCalledTimes(3);
    expect(mail.list.messages).toHaveLength(2); // every action put its row back
    expect(toasts.error).toHaveBeenCalledWith(expect.stringContaining(ES));
  });

  it("another failure does not reload the list", async () => {
    const load = vi.spyOn(mail, "loadList").mockResolvedValue();
    vi.spyOn(api, "setFlag").mockRejectedValue(typedError("network", "offline", "no_answer"));
    await mail.setSeen([mail.list.messages[0].id], false);
    expect(load).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledWith("No se pudo marcar como no leído: El servidor no respondió. Revisa el nombre del servidor, el puerto y tu conexión.");
  });
});

describe("toggleRead honours the selection", () => {
  it("marks a mixed selection read, and an all-read selection unread", async () => {
    const set = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    const [a, b] = mail.list.messages.map((m) => m.id);
    await mail.toggleRead([a, b]); // one is unread: mark read
    expect(set).toHaveBeenLastCalledWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 2, 5)], "seen", true);
    expect(mail.list.messages.every((m) => m.seen)).toBe(true);
    await mail.toggleRead([a, b]); // all read now: mark unread
    expect(set).toHaveBeenLastCalledWith([ref("a", "INBOX", 1, 5), ref("a", "INBOX", 2, 5)], "seen", false);
  });
});

describe("a row that is not live syncs the list first, once", () => {
  it("tells the user in Spanish when the server cannot confirm it, and sends nothing", async () => {
    mail.list.messages = [cachedRow("a", "INBOX", 1, 5)];
    vi.spyOn(mail, "loadList").mockResolvedValue();
    const set = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    await mail.setSeen([mail.list.messages[0].id], true);
    expect(set).not.toHaveBeenCalled();
    expect(toasts.error).toHaveBeenCalledWith("No se pudo sincronizar la carpeta, así que no se cambió nada. Inténtalo de nuevo con conexión.");
  });
});

describe("sending a reply stores \\Answered on the source only when the server did", () => {
  const replyDraft = (): ComposeDraft => ({ ...emptyDraft("a"), mode: "reply", source: refOfRow(mail.list.messages[0]) });
  const send = (draft: ComposeDraft) => mail.send(draft, { to: ["x@y.test"], cc: [], bcc: [] }, { html: "<p>x</p>", text: "x", attachments: [], forward: null });

  beforeEach(() => {
    mail.accounts.folders = { a: [...folders(), { path: "Sent", name: "Sent", delimiter: "/", role: "sent", selectable: true }] };
  });

  it("passes the source ref, then marks the row when the answer is `stored`", async () => {
    const sent = vi.spyOn(api, "sendMessage").mockResolvedValue({ answered: "stored" });
    await send(replyDraft());
    expect(sent.mock.calls[0][0].source).toEqual(ref("a", "INBOX", 1, 5));
    expect(mail.list.messages[0].answered).toBe(true);
    expect(toasts.success).toHaveBeenCalledWith("Mensaje enviado");
  });

  it("does not mark the row when storing failed, and says so in Spanish", async () => {
    vi.spyOn(api, "sendMessage").mockResolvedValue({ answered: "failed" });
    await send(replyDraft());
    expect(mail.list.messages[0].answered).toBe(false);
    expect(toasts.info).toHaveBeenCalledWith("Enviado, pero no se pudo marcar el mensaje original como respondido.");
  });

  it("a new message or a forward sends no source and marks nothing", async () => {
    const sent = vi.spyOn(api, "sendMessage").mockResolvedValue({ answered: "none" });
    await send({ ...emptyDraft("a"), mode: "forward", source: refOfRow(mail.list.messages[0]) });
    expect(sent.mock.calls[0][0].source).toBeNull();
    expect(mail.list.messages[0].answered).toBe(false);
  });
});

describe("batch and by-name commands", () => {
  it("removes every trusted sender in ONE call", async () => {
    const untrust = vi.spyOn(api, "untrustSenders").mockResolvedValue(null);
    vi.spyOn(api, "listTrustedSenders").mockResolvedValue([]);
    await mail.untrustSenders(["a@x.test", "b@y.test"]);
    expect(untrust).toHaveBeenCalledExactlyOnceWith(["a@x.test", "b@y.test"]);
  });

  it("reports a failed batch in Spanish and leaves the cache alone", async () => {
    vi.spyOn(api, "untrustSenders").mockRejectedValue(typedError("storage"));
    await mail.untrustSenders(["a@x.test"]);
    expect(toasts.error).toHaveBeenCalledWith("No se pudieron quitar los remitentes: Mindy no pudo guardar tus datos en este dispositivo.");
  });

  it("marks a folder read by account and folder name, without a generation", async () => {
    const mark = vi.spyOn(api, "markFolderRead").mockResolvedValue(3);
    vi.spyOn(mail, "selectFolder").mockResolvedValue();
    expect(await mail.markFolderRead("a", "INBOX")).toBe(3);
    expect(mark).toHaveBeenCalledExactlyOnceWith("a", "INBOX");
  });
});

describe("the context menu is explicit state", () => {
  it("the keyboard request opens it anchored to the cursor row (no coordinates), the pointer with its position", () => {
    mail.selection.cursorKey = mail.list.messages[1].id;
    mail.requestMoveMenu();
    expect(mail.ui.menu).toEqual({ at: null, rows: [mail.list.messages[1].id] });
    mail.closeMenu();
    mail.openMenu({ x: 4, y: 9 }, mail.list.messages[0].id);
    expect(mail.ui.menu).toEqual({ at: { x: 4, y: 9 }, rows: [mail.list.messages[0].id] });
  });

  it("the keyboard request opens on the selection, with no cursor or with the cursor on another row", () => {
    const ids = mail.list.messages.map((m) => m.id);
    select(mail, ids.slice(1));
    mail.selection.cursorKey = null;
    mail.requestMoveMenu();
    expect(mail.ui.menu).toEqual({ at: null, rows: ids.slice(1) });
    mail.closeMenu();
    mail.selection.cursorKey = ids[0];
    mail.requestMoveMenu();
    expect(mail.ui.menu?.rows).toEqual(ids.slice(1));
  });

  it("acts on the selection when the row is part of it, and never opens on a row that is not live", () => {
    select(mail, mail.list.messages.map((m) => m.id));
    mail.openMenu(null, mail.list.messages[0].id);
    expect(mail.ui.menu?.rows).toEqual(mail.list.messages.map((m) => m.id));
    mail.closeMenu();
    mail.list.messages = [cachedRow("a", "INBOX", 1, 5)];
    mail.openMenu(null, mail.list.messages[0].id);
    expect(mail.ui.menu).toBeNull();
  });
});

describe("action error toasts show the account display name instead of its UUID", () => {
  const UUID = "06ff8171-2eac-436d-a694-0a19ee3b4bc1";
  const makeAccount = (displayName: string, email = "ddv@example.com"): Account =>
    ({ id: UUID, displayName, email, username: email } as Account);

  beforeEach(() => {
    locale.value = "en";
    mail.list.current = { accountId: UUID, folder: "INBOX" };
    mail.accounts.items = [makeAccount(" DDV ")];
    mail.accounts.folders = { [UUID]: folders() };
    mail.list.messages = [live(UUID, "INBOX", 1, 5)];
    mail.list.total = 1;
  });

  it("uses the trimmed display name on delete, spam update and move failures without leaking the UUID", async () => {
    const id = mail.list.messages[0].id;
    const err = typedError("refused", "mailbox busy");

    vi.spyOn(api, "deleteMessages").mockRejectedValue(err);
    await mail.deleteRows([id]);
    expect(toasts.error).toHaveBeenLastCalledWith("Could not delete messages in INBOX (DDV): The server refused the request.");
    expect(vi.mocked(toasts.error).mock.lastCall?.[0]).not.toContain(UUID);

    vi.spyOn(api, "reportSpam").mockRejectedValue(err);
    await mail.reportSpam(true, [id]);
    expect(toasts.error).toHaveBeenLastCalledWith("Could not update messages in INBOX (DDV): The server refused the request.");
    expect(vi.mocked(toasts.error).mock.lastCall?.[0]).not.toContain(UUID);

    vi.spyOn(api, "moveMessages").mockRejectedValue(err);
    await mail.moveSelected(UUID, "Junk", [id]);
    expect(toasts.error).toHaveBeenLastCalledWith("Could not move messages in INBOX (DDV): The server refused the request.");
    expect(vi.mocked(toasts.error).mock.lastCall?.[0]).not.toContain(UUID);
  });

  it("uses the display name on folder discovery failure and missing special folder toasts", async () => {
    const id = mail.list.messages[0].id;
    delete mail.accounts.folders[UUID];
    vi.spyOn(api, "listFolders").mockRejectedValue(typedError("network", "offline"));
    await mail.moveToSpecial("archive", [id]);
    expect(toasts.error).toHaveBeenLastCalledWith("Could not load folders for account DDV: Could not reach the server. Check your connection. Retry loading folders.");
    expect(vi.mocked(toasts.error).mock.lastCall?.[0]).not.toContain(UUID);

    mail.accounts.folders = { [UUID]: [{ path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true }] };
    vi.spyOn(mail, "askForRole").mockResolvedValue(true);

    await mail.moveToSpecial("archive", [id]);
    expect(toasts.error).toHaveBeenLastCalledWith("No archive folder advertised for account DDV. Configure an archive folder on the server and refresh folders.");
    expect(vi.mocked(toasts.error).mock.lastCall?.[0]).not.toContain(UUID);

    await mail.moveToSpecial("junk", [id]);
    expect(toasts.error).toHaveBeenLastCalledWith("No junk folder advertised for account DDV. Configure a junk folder on the server and refresh folders.");
    expect(vi.mocked(toasts.error).mock.lastCall?.[0]).not.toContain(UUID);
  });

  it("falls back to email when displayName is empty, and to accountId only when the account is unknown", async () => {
    const id = mail.list.messages[0].id;
    vi.spyOn(api, "deleteMessages").mockRejectedValue(typedError("refused"));

    mail.accounts.items = [makeAccount("   ", "ddv@example.com")];
    await mail.deleteRows([id]);
    expect(toasts.error).toHaveBeenLastCalledWith("Could not delete messages in INBOX (ddv@example.com): The server refused the request.");
    expect(vi.mocked(toasts.error).mock.lastCall?.[0]).not.toContain(UUID);

    mail.accounts.items = [];
    await mail.deleteRows([id]);
    expect(toasts.error).toHaveBeenLastCalledWith(`Could not delete messages in INBOX (${UUID}): The server refused the request.`);
  });
});
