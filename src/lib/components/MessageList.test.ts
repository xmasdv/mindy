// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { mail } from "#lib/store.svelte";
import { live, ref, resetStore, select } from "#lib/test-support";
import { conversationToListRow } from "#lib/mail/conversations";
import type { Account } from "#lib/types";
import MessageList from "./MessageList.svelte";

const locale = vi.hoisted(() => ({ value: "es-419" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string, es: string) => (locale.value === "en" ? en : es), currentLocale: () => locale.value }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;

beforeEach(() => {
  vi.restoreAllMocks();
  locale.value = "es-419";
  resetStore(mail);
  mail.accounts.items = [account];
  mail.list.unified = false;
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.accounts.folders = { a: [{ path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true }] };
  mail.list.messages = [live("a", "INBOX", 1, 1, { subject: "Uno", seen: false }), live("a", "INBOX", 2, 1, { subject: "Dos", seen: true })];
  mail.list.total = 2;
});
afterEach(cleanup);

describe("the message list is a grid: rows with cells, the star in its own cell", () => {
  it("has a labelled multiselectable grid whose rows carry aria-selected and hold no button inside the row's main cell", () => {
    select(mail, [mail.list.messages[1].id]);
    render(MessageList);
    const grid = screen.getByRole("grid", { name: "Lista de mensajes" });
    expect(grid.getAttribute("aria-multiselectable")).toBe("true");
    const rows = within(grid).getAllByRole("row");
    expect(rows).toHaveLength(2);
    expect(rows.map((r) => r.getAttribute("aria-selected"))).toEqual(["false", "true"]);
    for (const row of rows) {
      const cells = within(row).getAllByRole("gridcell");
      expect(cells).toHaveLength(2);
      expect(within(cells[0]).queryAllByRole("button")).toHaveLength(0);
      expect(within(cells[1]).getByRole("button", { name: "Destacar" }).getAttribute("aria-pressed")).toBe("false");
    }
    expect(within(grid).queryAllByRole("option")).toHaveLength(0);
  });

  it("the star flags only its message and does not select or open the row", async () => {
    const user = userEvent.setup();
    const flag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    render(MessageList);
    const [first] = screen.getAllByRole("row");
    await user.click(within(first).getByRole("button", { name: "Destacar" }));
    await vi.waitFor(() => expect(flag).toHaveBeenCalledOnce());
    expect(flag.mock.calls[0][0]).toEqual([{ accountId: "a", folder: "INBOX", uidValidity: 1, uid: 1 }]);
    expect(mail.selection.selected.size).toBe(0);
    expect(mail.reader.openKey).toBeNull();
  });

  it("the quick delete button deletes only its message without deleting unrelated selected rows or opening the row", async () => {
    const user = userEvent.setup();
    mail.accounts.folders = {
      a: [
        { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
        { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true },
      ],
    };
    select(mail, [mail.list.messages[1].id]);
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("trashed");
    render(MessageList);
    const [first] = screen.getAllByRole("row");
    await user.click(within(first).getByRole("button", { name: "Eliminar mensaje" }));
    await vi.waitFor(() => expect(del).toHaveBeenCalledOnce());
    expect(del.mock.calls[0][0]).toEqual([{ accountId: "a", folder: "INBOX", uidValidity: 1, uid: 1 }]);
    expect([...mail.selection.selected]).toEqual([live("a", "INBOX", 2, 1).id]);
    expect(mail.reader.openKey).toBeNull();
  });

  it("the quick delete button asks permanent confirmation in Trash instead of deleting immediately", async () => {
    const user = userEvent.setup();
    mail.list.current = { accountId: "a", folder: "Trash" };
    mail.accounts.folders = {
      a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }],
    };
    mail.list.messages = [live("a", "Trash", 1, 1, { subject: "Uno" })];
    mail.list.total = 1;
    const del = vi.spyOn(api, "deleteMessages").mockResolvedValue("deleted");
    render(MessageList);
    const [first] = screen.getAllByRole("row");
    await user.click(within(first).getByRole("button", { name: "Eliminar mensaje" }));
    expect(del).not.toHaveBeenCalled();
    expect(mail.pendingDelete).toEqual([mail.list.messages[0].id]);
  });

  it("the quick delete button on a ConversationRow deletes all members of that conversation without deleting unrelated selected rows", async () => {
    const user = userEvent.setup();
    mail.accounts.folders = {
      a: [
        { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
        { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true },
      ],
    };
    const conv = conversationToListRow(
      {
        key: { kind: "server", root: "r1@example.com" },
        source: "threadrefs",
        latest: {
          uid: 10,
          from: [{ name: "Grace", email: "grace@example.com" }],
          subject: "Thread",
          date: "2026-10-01T12:00:00Z",
          seen: true,
          flagged: false,
          answered: false,
          preview: "Latest reply",
          senderVerified: false,
        },
        count: 2,
        unread: false,
        members: [ref("a", "INBOX", 10, 1), ref("a", "INBOX", 9, 1)],
        complete: true,
      },
      { accountId: "a", folder: "INBOX", uidValidity: 1 },
    );
    const other = live("a", "INBOX", 20, 1, { subject: "Other", date: "2026-10-01T11:00:00Z" });
    mail.list.messages = [conv, other];
    mail.list.total = 2;
    select(mail, [other.id]);
    const convAction = vi.spyOn(api, "conversationAction").mockResolvedValue({
      applied: 2,
      folder: { accountId: "a", folder: "INBOX", uidValidity: 1 },
    });
    render(MessageList);
    const [first] = screen.getAllByRole("row");
    await user.click(within(first).getByRole("button", { name: "Eliminar conversación" }));
    await vi.waitFor(() => expect(convAction).toHaveBeenCalledOnce());
    expect(convAction).toHaveBeenCalledWith([ref("a", "INBOX", 10, 1), ref("a", "INBOX", 9, 1)], "delete", null, false);
    expect([...mail.selection.selected]).toEqual([other.id]);
  });

  it("the aria-activedescendant names an id that exists even though the row id holds quotes and spaces", () => {
    mail.accounts.folders = { a: [{ path: "Sent Items", name: "Sent Items", delimiter: "/", role: null, selectable: true }] };
    mail.list.messages = [live("a", "Sent Items", 1, 1, { subject: "Uno" })];
    mail.selection.cursorKey = mail.list.messages[0].id;
    render(MessageList);
    const grid = screen.getByRole("grid");
    const id = grid.getAttribute("aria-activedescendant");
    expect(id).toBeTruthy();
    expect(id).not.toMatch(/\s/);
    expect(document.getElementById(id as string)?.getAttribute("role")).toBe("row");
  });
});

describe("unified empty state with account failures", () => {
  it("renders an alert with Retry instead of 'This folder is empty' when unified accounts fail", async () => {
    const user = userEvent.setup();
    locale.value = "en";
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [];
    mail.list.total = 0;
    mail.list.listLoading = false;
    mail.list.listError = null;
    mail.list.unifiedFailures = [{ accountId: "a", error: "timed out", kind: "timeout" }];
    const refresh = vi.spyOn(mail, "refresh").mockResolvedValue();

    render(MessageList);

    const grid = screen.getByRole("grid");
    const alert = within(grid).getByRole("alert");
    expect(alert.textContent).toContain("Couldn’t load messages");
    expect(alert.textContent).toContain("ada@example.com");
    expect(within(grid).queryByText("This folder is empty")).toBeNull();

    await user.click(within(alert).getByRole("button", { name: "Try again" }));
    expect(refresh).toHaveBeenCalledOnce();
  });

  it("keeps the normal empty state when unified has no failures", () => {
    locale.value = "en";
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [];
    mail.list.total = 0;
    mail.list.listLoading = false;
    mail.list.listError = null;
    mail.list.unifiedFailures = [];

    render(MessageList);

    const grid = screen.getByRole("grid");
    expect(within(grid).queryByRole("alert")).toBeNull();
    expect(within(grid).getByText("This folder is empty")).toBeTruthy();
  });

  it("rows have no tabindex attribute so Ctrl/Shift+Click cannot trigger a row-level focus outline", () => {
    render(MessageList);
    for (const row of screen.getAllByRole("row")) {
      expect(row.hasAttribute("tabindex")).toBe(false);
    }
  });

  it("never renders both .banner.warn and .state.error stacked when messages is empty", () => {
    locale.value = "en";
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [];
    mail.list.total = 0;
    mail.list.listLoading = false;
    mail.list.listError = null;
    mail.list.unifiedFailures = [{ accountId: "a", error: "timed out", kind: "timeout" }];

    const { container } = render(MessageList);

    expect(container.querySelector(".banner.warn")).toBeNull();
    expect(container.querySelector(".state.error")).not.toBeNull();
  });

  it("renders a calm non-error state when unified fails only with host_paused and messages is empty", () => {
    locale.value = "en";
    mail.list.unified = true;
    mail.list.current = null;
    mail.list.messages = [];
    mail.list.total = 0;
    mail.list.listLoading = false;
    mail.list.listError = null;
    mail.list.unifiedFailures = [{ accountId: "a", error: "paused", kind: "host_paused", detail: "mail.example.com", retryAfter: 60 }];

    const { container } = render(MessageList);

    expect(container.querySelector(".banner.warn")).toBeNull();
    expect(container.querySelector(".state.error")).toBeNull();
    expect(screen.getByText(/Reconnecting to mail\.example\.com shortly\./)).toBeTruthy();
  });

  it("rows have no .more-btn and right-clicking a row opens the context menu", async () => {
    const { container } = render(MessageList);
    expect(container.querySelector(".more-btn")).toBeNull();
    const [first] = screen.getAllByRole("row");
    await fireEvent.contextMenu(first, { clientX: 80, clientY: 90 });
    expect(mail.ui.menu).toEqual({ at: { x: 80, y: 90 }, rows: [mail.list.messages[0].id] });
    expect(await screen.findByRole("menu")).toBeTruthy();
  });
});
