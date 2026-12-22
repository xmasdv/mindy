// @vitest-environment happy-dom
import { cleanup, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mail } from "#lib/store.svelte";
import { SIDEBAR_COLLAPSED_KEY } from "#lib/stores/prefs.svelte";
import { live, resetStore, rowKey, select } from "#lib/test-support";
import { modals } from "#lib/modal-state.svelte";
import { ui } from "#lib/ui.svelte";
import type { Account } from "#lib/types";
import Page from "./+page.svelte";
import { printMessageNow } from "#lib/message-actions";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
vi.mock("#lib/message-actions", async (importOriginal) => ({ ...(await importOriginal<typeof import("#lib/message-actions")>()), printMessageNow: vi.fn(() => Promise.resolve()) }));

// Startup (mail.init) reloads the inbox a few ms after mount, and that reload closes the reader.
// Left running, it can land inside a later test (or a later test's key press) and wipe the state it seeded.
// Stubbed for every test here: these tests cover the page's handlers, not startup.
let init: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  localStorage.clear();
  mail.prefs.setSidebarCollapsed(false);
  resetStore(mail);
  init = vi.spyOn(mail, "init").mockResolvedValue(undefined);
  mail.accounts.loaded = true; // what init sets after loading accounts; the page waits for it
});
afterEach(() => {
  init.mockRestore();
  cleanup();
});

describe("the page owns the one permanent-delete confirmation", () => {
  it("shows it for the pending rows, and Cancel drops the request without deleting", async () => {
    const user = userEvent.setup();
    mail.list.messages = [live("a", "Trash", 1, 1), live("a", "Trash", 2, 1)];
    render(Page);
    mail.accounts.folders = { a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    select(mail, mail.list.messages.map(rowKey));
    await mail.requestDelete();
    await tick();
    const dialog = await screen.findByRole("alertdialog", { name: "Delete permanently?", hidden: true });
    expect(dialog.textContent).toContain("Permanently delete 2 messages. This can't be undone.");
    expect(document.querySelectorAll("[role=alertdialog]")).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: "Cancel", hidden: true }));
    expect(mail.pendingDelete).toBeNull();
    expect(mail.list.messages).toHaveLength(2);
  });

  it("the Delete key acts on the whole selection when no message is open and there is no cursor", async () => {
    const user = userEvent.setup();
    mail.list.messages = [live("a", "Trash", 1, 1), live("a", "Trash", 2, 1), live("a", "Trash", 3, 1)];
    render(Page);
    mail.accounts.folders = { a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    select(mail, mail.list.messages.slice(0, 2).map(rowKey));
    mail.selection.cursorKey = null;
    mail.reader.openKey = null;
    await user.keyboard("{Delete}");
    const dialog = await screen.findByRole("alertdialog", { name: "Delete permanently?", hidden: true });
    expect(dialog.textContent).toContain("Permanently delete 2 messages.");
    expect(mail.pendingDelete).toEqual(mail.list.messages.slice(0, 2).map(rowKey));
  });

  it("keyboard shortcuts stay off while a Modal is open and come back when it closes", async () => {
    const user = userEvent.setup();
    mail.accounts.items = [{
      id: "a",
      email: "ada@example.com",
      username: "ada@example.com",
      displayName: "Ada",
      imap: { host: "imap.example.com", port: 993, security: "tls" },
      smtp: { host: "smtp.example.com", port: 465, security: "tls" },
    } as Account];
    mail.list.messages = [live("a", "Trash", 1, 1)];
    mail.accounts.folders = { a: [{ path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true }] };
    const startCompose = vi.spyOn(mail, "startCompose").mockImplementation(() => {});
    render(Page);
    select(mail, mail.list.messages.map(rowKey));
    await mail.requestDelete();
    const dialog = await screen.findByRole("alertdialog", { name: "Delete permanently?", hidden: true });
    await vi.waitFor(() => expect(modals.open).toBe(true));
    await user.keyboard("{Control>}n{/Control}");
    expect(startCompose).not.toHaveBeenCalled();
    expect(mail.ui.addAccountOpen).toBe(false);
    await user.click(within(dialog).getByRole("button", { name: "Cancel", hidden: true }));
    await tick();
    expect(modals.open).toBe(false);
    await user.keyboard("{Control>}n{/Control}");
    expect(startCompose).toHaveBeenCalledWith("new");
  });

  it("opening Add account from Settings closes Settings so dialogs never stack, and cancelling returns to Settings", async () => {
    const user = userEvent.setup();
    ui.settingsOpen = false;
    mail.accounts.items = [{
      id: "a",
      email: "ada@example.com",
      username: "ada@example.com",
      displayName: "Ada",
      imap: { host: "imap.example.com", port: 993, security: "tls" },
      smtp: { host: "smtp.example.com", port: 465, security: "tls" },
    } as Account];
    render(Page);

    ui.settingsOpen = true;
    await tick();
    expect(screen.getByRole("dialog", { name: "Settings", hidden: true })).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Accounts", hidden: true }));
    await user.click(screen.getByRole("button", { name: "Add account", hidden: true }));
    await tick();
    expect(document.querySelectorAll("dialog")).toHaveLength(1);
    expect(screen.queryByRole("dialog", { name: "Settings", hidden: true })).toBeNull();
    expect(screen.getByRole("dialog", { name: "Which email do you want to add?", hidden: true })).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Cancel", hidden: true }));
    await tick();
    expect(ui.settingsOpen).toBe(true);
    expect(screen.getByRole("dialog", { name: "Settings", hidden: true })).toBeTruthy();
    ui.settingsOpen = false;
  });
});

describe("Ctrl+P prints the open message", () => {
  beforeEach(() => {
    vi.mocked(printMessageNow).mockClear(); // the mock is shared: count only this test's calls
    mail.accounts.items = [{
      id: "a",
      email: "ada@example.com",
      username: "ada@example.com",
      displayName: "Ada",
      imap: { host: "imap.example.com", port: 993, security: "tls" },
      smtp: { host: "smtp.example.com", port: 465, security: "tls" },
    } as Account];
    const row = live("a", "INBOX", 7, 1, { seen: true, subject: "Plan" });
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = [row];
    mail.reader.openKey = rowKey(row);
    mail.reader.openRef = { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 7 };
    mail.reader.detail = { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 7, subject: "Plan", from: [], to: [], cc: [], replyTo: [], date: null, messageId: null, references: [], html: "", text: "body", attachments: [], remoteImages: "none", trackersBlocked: 0 } as never;
  });

  it("prints the message open in the reader", async () => {
    const user = userEvent.setup();
    render(Page);
    // Wait for the reader to render and for the page's startup to settle, so no dialog swallows the key.
    await screen.findByRole("heading", { name: "Plan" });
    await vi.waitFor(() => expect(modals.open).toBe(false));
    await vi.waitFor(() => expect(mail.reader.openRef).not.toBeNull());
    await user.keyboard("{Control>}p{/Control}");
    expect(printMessageNow).toHaveBeenCalledWith(expect.objectContaining({ accountId: "a", uid: 7 }));
  });

  it("prints as soon as the message is open, even while its body is still loading", async () => {
    const user = userEvent.setup();
    mail.reader.detail = null;
    mail.reader.detailLoading = true;
    render(Page);
    await screen.findByRole("heading", { name: "Plan" });
    await vi.waitFor(() => expect(modals.open).toBe(false));
    await user.keyboard("{Control>}p{/Control}");
    expect(printMessageNow).toHaveBeenCalledWith(expect.objectContaining({ accountId: "a", uid: 7 }));
  });

  it("does not print while typing in a field", async () => {
    const user = userEvent.setup();
    render(Page);
    await screen.findByRole("heading", { name: "Plan" });
    await vi.waitFor(() => expect(modals.open).toBe(false));
    const field = document.createElement("textarea");
    document.body.append(field);
    field.focus();
    await user.keyboard("{Control>}p{/Control}");
    field.remove();
    expect(printMessageNow).not.toHaveBeenCalled();
  });
});

describe("sidebar collapse preference and narrow-window rail", () => {
  function setWindowWidth(width: number) {
    Object.defineProperty(window, "innerWidth", { value: width, configurable: true, writable: true });
    window.dispatchEvent(new Event("resize"));
  }

  beforeEach(() => {
    setWindowWidth(1280);
    mail.accounts.loaded = true;
    mail.accounts.items = [{ id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada", imap: { host: "imap.example.com" } } as Account];
  });

  it("collapses from the footer button at wide width, persists to localStorage, and expands back clearing the pref", async () => {
    const user = userEvent.setup();
    render(Page);
    await tick();

    const nav = screen.getByRole("navigation", { name: "Accounts and folders" });
    expect(nav.classList.contains("rail")).toBe(false);

    // Footer collapse button sits to the left of Add account.
    const collapseBtn = screen.getByRole("button", { name: "Collapse sidebar" });
    const addBtn = screen.getByRole("button", { name: /Add account/i });
    expect(collapseBtn.compareDocumentPosition(addBtn) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    await user.click(collapseBtn);
    await tick();
    expect(nav.classList.contains("rail")).toBe(true);
    expect(localStorage.getItem(SIDEBAR_COLLAPSED_KEY)).toBe("true");
    expect(mail.prefs.sidebarCollapsed).toBe(true);

    // Both top and bottom expand buttons are present in the rail; clicking the bottom one expands and clears the pref.
    const expandBtns = screen.getAllByRole("button", { name: "Expand sidebar" });
    expect(expandBtns).toHaveLength(2);
    await user.click(expandBtns[1]);
    await tick();

    expect(nav.classList.contains("rail")).toBe(false);
    expect(localStorage.getItem(SIDEBAR_COLLAPSED_KEY)).toBe("false");
    expect(mail.prefs.sidebarCollapsed).toBe(false);
  });

  it("starts in rail mode at wide width when sidebarCollapsed is persisted", async () => {
    localStorage.setItem(SIDEBAR_COLLAPSED_KEY, "true");
    render(Page);
    await tick();

    const nav = screen.getByRole("navigation", { name: "Accounts and folders" });
    expect(nav.classList.contains("rail")).toBe(true);
  });

  it("keeps narrow-window auto-collapse independent of the persisted pref", async () => {
    const user = userEvent.setup();
    setWindowWidth(900);
    render(Page);
    await tick();

    const nav = screen.getByRole("navigation", { name: "Accounts and folders" });
    expect(nav.classList.contains("rail")).toBe(true);
    expect(mail.prefs.sidebarCollapsed).toBe(false);

    // Expanding in narrow mode opens it temporarily; collapsing again does not persist collapsedPref.
    await user.click(screen.getAllByRole("button", { name: "Expand sidebar" })[0]);
    await tick();
    expect(nav.classList.contains("rail")).toBe(false);
    expect(mail.prefs.sidebarCollapsed).toBe(false);

    await user.click(screen.getByRole("button", { name: "Collapse sidebar" }));
    await tick();
    expect(nav.classList.contains("rail")).toBe(true);
    expect(mail.prefs.sidebarCollapsed).toBe(false);

    // Resizing back to wide width restores the expanded sidebar.
    setWindowWidth(1280);
    await tick();
    expect(nav.classList.contains("rail")).toBe(false);
  });

  it("toggles the sidebar with Ctrl+\\", async () => {
    const user = userEvent.setup();
    render(Page);
    await tick();

    const nav = screen.getByRole("navigation", { name: "Accounts and folders" });
    expect(nav.classList.contains("rail")).toBe(false);

    await user.keyboard("{Control>}\\{/Control}");
    await tick();
    expect(nav.classList.contains("rail")).toBe(true);
    expect(mail.prefs.sidebarCollapsed).toBe(true);

    await user.keyboard("{Control>}\\{/Control}");
    await tick();
    expect(nav.classList.contains("rail")).toBe(false);
    expect(mail.prefs.sidebarCollapsed).toBe(false);
  });
});
