// @vitest-environment happy-dom
import { render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { mail } from "#lib/store.svelte";
import { view } from "#lib/view.svelte";
import { live, refOfRow, resetStore, rowKey, select } from "#lib/test-support";
import type { Account, MessageDetail } from "#lib/types";
import Sidebar from "./Sidebar.svelte";
import MessageList from "./MessageList.svelte";
import Reader from "./Reader.svelte";
import SelectionToolbar from "./SelectionToolbar.svelte";
import TitleBar from "./TitleBar.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada", imap: { host: "imap.example.com" } } as Account;
const detail = {
  accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3, subject: "Plan", from: [{ name: "Alan", email: "alan@example.org" }], to: [], cc: [], replyTo: [],
  date: null, messageId: "<m@x>", references: [], html: "<p>Hi</p>", text: "Hi", attachments: [], remoteImages: "none",
} as unknown as MessageDetail;

function openMessage() {
  mail.accounts.items = [account];
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.list.messages = [live("a", "INBOX", 3, 1, { seen: true, subject: "Plan" })];
  mail.reader.openKey = rowKey(mail.list.messages[0]);
  mail.reader.openRef = refOfRow(mail.list.messages[0]);
  mail.reader.detail = detail;
}

beforeEach(() => {
  vi.restoreAllMocks();
  resetStore(mail);
  openMessage();
});

describe("integrated window chrome", () => {
  it("is only the three localized window controls, inert in the browser preview, with no own label or logo", () => {
    const { container } = render(TitleBar);
    const bar = screen.getByRole("toolbar", { name: "Window controls" });
    const buttons = within(bar).getAllByRole("button") as HTMLButtonElement[];
    expect(buttons.map((b) => b.getAttribute("aria-label"))).toEqual(["Minimize", "Maximize", "Close"]);
    expect(buttons.every((b) => b.disabled)).toBe(true);
    expect(container.textContent?.trim()).toBe("");
    expect(container.querySelector("[data-tauri-drag-region]")).toBeNull();
    expect(document.documentElement.hasAttribute("data-window-controls")).toBe(true);
  });

  it("the sidebar brand row, the list toolbar and the reader toolbar are drag regions; reader buttons are not", () => {
    mail.accounts.items = [];
    const sidebar = render(Sidebar);
    expect(sidebar.container.querySelector(".brand")?.hasAttribute("data-tauri-drag-region")).toBe(true);
    sidebar.unmount();
    const list = render(MessageList);
    const header = list.container.querySelector("header.toolbar");
    expect(header?.hasAttribute("data-tauri-drag-region")).toBe(true);
    list.unmount();
    const reader = render(Reader);
    const toolbar = screen.getByRole("toolbar", { name: "Message actions" });
    expect(toolbar.hasAttribute("data-tauri-drag-region")).toBe(true);
    expect(reader.container.querySelectorAll("button[data-tauri-drag-region]")).toHaveLength(0);
  });
});

describe("reader toolbar", () => {
  it("has no close button; Back to list appears only when the list pane is hidden", async () => {
    const original = view.pane;
    try {
      view.pane = "right";
      const reader = render(Reader);
      expect(screen.queryByRole("button", { name: "Close message" })).toBeNull();
      expect(screen.queryByRole("button", { name: "Back" })).toBeNull();
      expect(screen.getByRole("button", { name: "Reply" })).toBeTruthy();
      reader.unmount();
      view.pane = "hidden";
      const close = vi.spyOn(mail, "closeReader").mockImplementation(async () => {});
      render(Reader);
      await tick();
      const toolbar = screen.getByRole("toolbar", { name: "Message actions" });
      const buttons = within(toolbar).getAllByRole("button");
      expect(buttons[0].textContent).toContain("Back");
      expect(buttons[1].textContent).toContain("Reply");
      await userEvent.setup().click(buttons[0]);
      expect(close).toHaveBeenCalledOnce();
    } finally {
      view.pane = original;
    }
  });
});

describe("selection toolbar", () => {
  it("is one row with the actions, no old select + Move button, and acts on the selection", async () => {
    const user = userEvent.setup();
    mail.list.messages = [live("a", "INBOX", 1, 1), live("a", "INBOX", 2, 1)];
    select(mail, mail.list.messages.map(rowKey));
    const request = vi.spyOn(mail, "requestDelete").mockImplementation(async () => {});
    const clear = vi.spyOn(mail, "clearSelection").mockImplementation(async () => {});
    render(SelectionToolbar);
    const bar = screen.getByRole("toolbar", { name: "Selected message actions" });
    expect(bar.textContent).toContain("2 selected");
    for (const name of ["Archive", "Mark as read", "Mark as unread", "Move to…", "Delete", "Clear selection"]) {
      expect(within(bar).getByRole("button", { name })).toBeTruthy();
    }
    expect(bar.querySelector("select")).toBeNull();
    await user.click(within(bar).getByRole("button", { name: "Delete" }));
    expect(request).toHaveBeenCalledOnce();
    await user.click(within(bar).getByRole("button", { name: "Clear selection" }));
    expect(clear).toHaveBeenCalledOnce();
  });

  it("disables the batch actions while a batch is running", () => {
    select(mail, [rowKey(mail.list.messages[0])]);
    mail.selection.batchBusy = true;
    try {
      render(SelectionToolbar);
      for (const name of ["Delete", "Mark as read", "Move to…"]) expect((screen.getByRole("button", { name }) as HTMLButtonElement).disabled).toBe(true);
    } finally {
      mail.selection.batchBusy = false;
    }
  });
});

describe("retry buttons", () => {
  it("Sidebar folder-error Retry calls api.retryAccount before mail.loadFolders", async () => {
    const order: string[] = [];
    const retryAccount = vi.spyOn(api, "retryAccount").mockImplementation(async () => {
      order.push("retryAccount");
      return null;
    });
    const loadFolders = vi.spyOn(mail, "loadFolders").mockImplementation(async () => {
      order.push("loadFolders");
      return [];
    });
    mail.accounts.items = [account];
    mail.accounts.expanded = { a: true };
    mail.accounts.foldersError = { a: "Sign-in failed. Check your credentials." };

    render(Sidebar);
    await userEvent.setup().click(screen.getByRole("button", { name: "Retry" }));
    await vi.waitFor(() => expect(loadFolders).toHaveBeenCalledWith("a"));
    expect(retryAccount).toHaveBeenCalledWith("a");
    expect(order).toEqual(["retryAccount", "loadFolders"]);
  });

  it("MessageList error Retry calls api.retryAccount before mail.refresh", async () => {
    const order: string[] = [];
    const retryAccount = vi.spyOn(api, "retryAccount").mockImplementation(async () => {
      order.push("retryAccount");
      return null;
    });
    const refresh = vi.spyOn(mail, "refresh").mockImplementation(async () => {
      order.push("refresh");
    });
    mail.accounts.items = [account];
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = [];
    mail.list.listError = "Sign-in failed. Check your credentials.";

    render(MessageList);
    await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
    await vi.waitFor(() => expect(refresh).toHaveBeenCalledTimes(1));
    expect(retryAccount).toHaveBeenCalledWith("a");
    expect(order).toEqual(["retryAccount", "refresh"]);
  });
});
