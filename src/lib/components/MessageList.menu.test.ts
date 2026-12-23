// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { exportMessageNow, printMessageNow } from "#lib/message-actions";
import { mail } from "#lib/store.svelte";
import { live, resetStore } from "#lib/test-support";
import type { Account } from "#lib/types";
import MessageList from "./MessageList.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
vi.mock("#lib/message-actions", async (importOriginal) => ({
  ...(await importOriginal<typeof import("#lib/message-actions")>()),
  printMessageNow: vi.fn(() => Promise.resolve()),
  exportMessageNow: vi.fn(() => Promise.resolve()),
}));

const account = {
  id: "a",
  email: "ada@example.com",
  username: "ada@example.com",
  displayName: "Ada",
  imap: { host: "imap.example.com", port: 993, security: "tls" },
  smtp: { host: "smtp.example.com", port: 465, security: "tls" },
} as Account;

beforeEach(() => {
  resetStore(mail);
  mail.accounts.items = [account];
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.list.messages = [live("a", "INBOX", 1, 1, { subject: "One" }), live("a", "INBOX", 2, 1, { subject: "Two" })];
});
afterEach(cleanup);

describe("message row context menu: print and export", () => {
  it("offers Print / Save PDF and Export .eml for one row and prints or exports that row", async () => {
    const user = userEvent.setup();
    mail.ui.menu = { at: { x: 10, y: 10 }, rows: [mail.list.messages[0].id] };
    render(MessageList);
    const print = await screen.findByRole("menuitem", { name: "Print / Save PDF" });
    expect(print.hasAttribute("disabled")).toBe(false);
    await user.click(print);
    expect(printMessageNow).toHaveBeenCalledWith(expect.objectContaining({ accountId: "a", uid: 1 }));

    mail.ui.menu = { at: { x: 10, y: 10 }, rows: [mail.list.messages[1].id] };
    await user.click(await screen.findByRole("menuitem", { name: "Export .eml" }));
    expect(exportMessageNow).toHaveBeenCalledWith(expect.objectContaining({ accountId: "a", uid: 2 }));
  });

  it("disables both for a multi-selection", async () => {
    mail.ui.menu = { at: { x: 10, y: 10 }, rows: mail.list.messages.map((m) => m.id) };
    render(MessageList);
    expect((await screen.findByRole("menuitem", { name: "Print / Save PDF" })).hasAttribute("disabled")).toBe(true);
    expect((await screen.findByRole("menuitem", { name: "Export .eml" })).hasAttribute("disabled")).toBe(true);
  });

  it("opens the row menu anchored to the row's more-actions button and preserves multi-selection", async () => {
    const user = userEvent.setup();
    mail.selectAllVisible();
    render(MessageList);
    const moreButtons = screen.getAllByRole("button", { name: /^Actions for / });
    expect(moreButtons).toHaveLength(2);
    vi.spyOn(moreButtons[0], "getBoundingClientRect").mockReturnValue({
      left: 100,
      right: 120,
      top: 40,
      bottom: 60,
      width: 20,
      height: 20,
      x: 100,
      y: 40,
      toJSON: () => ({}),
    });

    await user.click(moreButtons[0]);

    expect(mail.ui.menu).toEqual({
      at: { x: 120, y: 60 },
      rows: [mail.list.messages[0].id, mail.list.messages[1].id],
    });
    expect(await screen.findByRole("menu", { name: "Message actions" })).toBeTruthy();
    expect(mail.selection.selected.size).toBe(2);
  });
});
