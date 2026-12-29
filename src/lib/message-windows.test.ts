// @vitest-environment happy-dom
import { render, fireEvent, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import messageCapRaw from "../../src-tauri/capabilities/message.json?raw";
import defaultCapRaw from "../../src-tauri/capabilities/default.json?raw";
import { api } from "./api";
import MessageRow from "./components/MessageRow.svelte";
import MessageWindow from "./components/MessageWindow.svelte";
import { t } from "./i18n";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import * as messageWindows from "./message-windows";
import {
  buildMessageRoute,
  clearMessageWindow,
  clearMessageWindows,
  findWindowShowingMessage,
  openMessageInWindow,
  parseLocalEmlRoute,
  parseMessageRoute,
  setMessageWindowRef,
} from "./message-windows";
import type { MessageDetail, MessageRef } from "./types";

const refA: MessageRef = {
  accountId: "acc-1",
  folder: "INBOX/Sub Folder & Co",
  uidValidity: 42,
  uid: 101,
};

const refB: MessageRef = {
  accountId: "acc-2",
  folder: "Sent",
  uidValidity: 7,
  uid: 55,
};

/** Runs (or opens the submenu of) an action that lives in the toolbar's "···" menu. */
async function fromMore(name: string) {
  await fireEvent.click(screen.getByRole("button", { name: t("common.moreActions") }));
  await fireEvent.click(await screen.findByRole("menuitem", { name }));
}

describe("message route encoding and parsing", () => {
  it("round-trips a MessageRef with reserved characters through percent-encoding", () => {
    const route = buildMessageRoute(refA);
    expect(route.startsWith("/message?")).toBe(true);
    const query = route.slice("/message".length);
    expect(parseMessageRoute(query)).toEqual(refA);
  });

  it("rejects missing or invalid route parameters", () => {
    expect(parseMessageRoute("")).toBeNull();
    expect(parseMessageRoute("?accountId=a&folder=INBOX&uidValidity=0&uid=1")).toBeNull();
    expect(parseMessageRoute("?accountId=a&folder=INBOX&uidValidity=1&uid=abc")).toBeNull();
    expect(parseMessageRoute("?accountId=&folder=INBOX&uidValidity=1&uid=2")).toBeNull();
    expect(parseMessageRoute("?accountId=a&folder=&uidValidity=1&uid=2")).toBeNull();
  });

  it("parses valid localEmlId routes and rejects path-like or malformed ids", () => {
    expect(parseLocalEmlRoute("?localEmlId=550e8400-e29b-41d4-a716-446655440000")).toBe(
      "550e8400-e29b-41d4-a716-446655440000",
    );
    expect(parseLocalEmlRoute("")).toBeNull();
    expect(parseLocalEmlRoute("?localEmlId=")).toBeNull();
    expect(parseLocalEmlRoute("?localEmlId=../secret.eml")).toBeNull();
    expect(parseLocalEmlRoute("?localEmlId=/etc/passwd")).toBeNull();
    expect(parseLocalEmlRoute("?localEmlId=has%20space")).toBeNull();
  });
});

describe("message window registry and double-click routing", () => {
  beforeEach(() => {
    clearMessageWindows();
  });

  it("opens a new window when the message is not already open, and focuses it on repeat", async () => {
    const open = vi.fn(async () => "message-1");
    const focus = vi.fn(async () => true);

    const first = await openMessageInWindow(refA, { open, focus });
    expect(first).toBe("message-1");
    expect(open).toHaveBeenCalledTimes(1);
    expect(open).toHaveBeenCalledWith(refA);
    expect(focus).not.toHaveBeenCalled();
    expect(findWindowShowingMessage(refA)).toBe("message-1");

    const second = await openMessageInWindow(refA, { open, focus });
    expect(second).toBe("message-1");
    expect(open).toHaveBeenCalledTimes(1);
    expect(focus).toHaveBeenCalledTimes(1);
    expect(focus).toHaveBeenCalledWith("message-1");
  });

  it("opens a separate window for a different message", async () => {
    const open = vi.fn().mockResolvedValueOnce("message-1").mockResolvedValueOnce("message-2");
    const focus = vi.fn(async () => true);

    expect(await openMessageInWindow(refA, { open, focus })).toBe("message-1");
    expect(await openMessageInWindow(refB, { open, focus })).toBe("message-2");
    expect(open).toHaveBeenCalledTimes(2);
    expect(findWindowShowingMessage(refA)).toBe("message-1");
    expect(findWindowShowingMessage(refB)).toBe("message-2");
  });

  it("reopens when focus reports the previous window was already closed", async () => {
    setMessageWindowRef("message-9", refA);
    const open = vi.fn(async () => "message-10");
    const focus = vi.fn(async () => false);

    const label = await openMessageInWindow(refA, { open, focus });
    expect(focus).toHaveBeenCalledWith("message-9");
    expect(open).toHaveBeenCalledTimes(1);
    expect(label).toBe("message-10");
    expect(findWindowShowingMessage(refA)).toBe("message-10");

    clearMessageWindow("message-10");
    expect(findWindowShowingMessage(refA)).toBeNull();
  });
});

describe("message window capability", () => {
  it("targets message-* with destroy allowed and no main-only or updater permissions", () => {
    const cap = JSON.parse(messageCapRaw) as {
      identifier: string;
      windows: string[];
      permissions: unknown[];
    };
    const defaultCap = JSON.parse(defaultCapRaw) as {
      windows: string[];
    };

    expect(cap.identifier).toBe("message");
    expect(cap.windows).toEqual(["message-*"]);
    expect(defaultCap.windows).toEqual(["main"]);

    const permNames = cap.permissions.map((p) => (typeof p === "string" ? p : (p as { identifier: string }).identifier));
    expect(permNames).toContain("core:window:allow-close");
    expect(permNames).toContain("core:window:allow-destroy");
    expect(permNames).toContain("core:event:allow-emit");
    expect(permNames).toContain("core:event:allow-listen");
    expect(permNames.some((p) => p.includes("updater") || p.includes("autostart") || p.includes("notification"))).toBe(false);
  });
});

describe("MessageRow click vs double-click", () => {
  it("single-click calls onchoose without onopenwindow; dblclick calls onopenwindow (except on star)", async () => {
    const onchoose = vi.fn();
    const onopenwindow = vi.fn();
    const { container } = render(MessageRow, {
      props: {
        message: {
          id: "acc-1|INBOX|1|10",
          state: "live",
          size: 128,
          ref: { accountId: "acc-1", folder: "INBOX", uidValidity: 1, uid: 10 },
          from: [{ name: "Ana", email: "ana@example.com" }],
          to: [{ name: "You", email: "you@example.com" }],
          subject: "Hello",
          preview: "Preview",
          date: "2026-12-14T10:00:00Z",
          seen: false,
          flagged: false,
          answered: false,
          hasAttachments: false,
          senderVerified: false,
        },
        rowIndex: 1,
        compact: false,
        showRecipients: false,
        selected: false,
        cursor: false,
        open: false,
        account: null,
        onpress: vi.fn(),
        onchoose,
        onopenwindow,
        oncontext: vi.fn(),
        ontoggleflag: vi.fn(),
        ondelete: vi.fn(),
      },
    });

    const row = container.querySelector('[role="row"]') as HTMLElement;
    expect(row).toBeTruthy();

    await fireEvent.click(row);
    expect(onchoose).toHaveBeenCalledTimes(1);
    expect(onopenwindow).not.toHaveBeenCalled();

    await fireEvent.dblClick(row);
    expect(onopenwindow).toHaveBeenCalledTimes(1);

    const star = container.querySelector("button.star") as HTMLElement;
    await fireEvent.dblClick(star);
    expect(onopenwindow).toHaveBeenCalledTimes(1);

    const del = container.querySelector("button.delete-btn") as HTMLElement;
    await fireEvent.dblClick(del);
    expect(onopenwindow).toHaveBeenCalledTimes(1);
  });
});

describe("MessageWindow reply and forward routing", () => {
  it("Reply, Reply all, and Forward open a compose window with mode and source ref", async () => {
    vi.spyOn(mail, "loadAccounts").mockResolvedValue();
    vi.spyOn(mail, "loadFolders").mockResolvedValue([]);
    vi.spyOn(api, "getMessage").mockResolvedValue({
      accountId: refA.accountId,
      folder: refA.folder,
      uidValidity: refA.uidValidity,
      uid: refA.uid,
      messageId: "<msg-1@example.com>",
      references: [],
      from: [{ name: "Ana", email: "ana@example.com" }],
      to: [{ name: "You", email: "you@example.com" }],
      cc: [],
      replyTo: [],
      subject: "Quarterly update",
      date: "2026-12-14T10:00:00Z",
      text: "Hello team",
      html: "<p>Hello team</p>",
      remoteImages: "none",
      trackersBlocked: 0,
      seen: true,
      flagged: false,
      senderState: { kind: "unknown" },
      attachments: [],
    });
    const openCompose = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-1");

    render(MessageWindow, {
      props: {
        ref: refA,
        onclose: vi.fn(),
      },
    });

    const replyBtn = await screen.findByRole("button", { name: t("compose.title.reply") });
    await vi.waitFor(() => expect((replyBtn as HTMLButtonElement).disabled).toBe(false));

    await fireEvent.click(replyBtn);
    await fromMore(t("compose.title.replyAll"));
    await fromMore(t("compose.title.forward"));

    expect(openCompose).toHaveBeenNthCalledWith(1, refA.accountId, {
      mode: "reply",
      sourceFolder: refA.folder,
      sourceUid: refA.uid,
      sourceUidValidity: refA.uidValidity,
    });
    expect(openCompose).toHaveBeenNthCalledWith(2, refA.accountId, {
      mode: "replyAll",
      sourceFolder: refA.folder,
      sourceUid: refA.uid,
      sourceUidValidity: refA.uidValidity,
    });
    expect(openCompose).toHaveBeenNthCalledWith(3, refA.accountId, {
      mode: "forward",
      sourceFolder: refA.folder,
      sourceUid: refA.uid,
      sourceUidValidity: refA.uidValidity,
    });
  });
});

function makeDetail(overrides: Partial<MessageDetail> = {}): MessageDetail {
  return {
    accountId: refA.accountId,
    folder: refA.folder,
    uidValidity: refA.uidValidity,
    uid: refA.uid,
    messageId: "<msg-1@example.com>",
    references: [],
    from: [{ name: "Ana", email: "ana@example.com" }],
    to: [{ name: "You", email: "you@example.com" }],
    cc: [],
    replyTo: [],
    subject: "Quarterly update",
    date: "2026-12-14T10:00:00Z",
    text: "Hello team",
    html: "<p>Hello team</p>",
    remoteImages: "none",
    trackersBlocked: 0,
    attachments: [],
    seen: true,
    flagged: false,
    ...overrides,
  } as MessageDetail;
}

describe("MessageWindow flags, reading mode, and move failure handling", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    toasts.items.splice(0);
    mail.prefs.reading = { mode: "open", seconds: 3 };
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("starred message shows Remove flag in the Mark menu and does not emit mail:changed when already read", async () => {
    vi.spyOn(mail, "loadAccounts").mockResolvedValue();
    vi.spyOn(mail, "loadFolders").mockResolvedValue([]);
    vi.spyOn(api, "getMessage").mockResolvedValue(makeDetail({ seen: true, flagged: true }));
    const notify = vi.spyOn(messageWindows, "notifyMailChanged").mockResolvedValue();

    render(MessageWindow, { props: { ref: refA, onclose: vi.fn() } });
    const markBtn = await screen.findByRole("button", { name: t("reader.mark") });
    await vi.waitFor(() => expect((markBtn as HTMLButtonElement).disabled).toBe(false));

    expect(markBtn.classList.contains("active")).toBe(true);
    expect(notify).not.toHaveBeenCalled();

    await fireEvent.click(markBtn);
    expect(await screen.findByRole("menuitem", { name: t("reader.unflag") })).toBeTruthy();
  });

  it("respects Reading mode manual and delay for unread messages", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    mail.prefs.reading = { mode: "delay", seconds: 2 };
    vi.spyOn(mail, "loadAccounts").mockResolvedValue();
    vi.spyOn(mail, "loadFolders").mockResolvedValue([]);
    vi.spyOn(api, "getMessage").mockResolvedValue(makeDetail({ seen: false, flagged: false }));
    const setFlag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    const notify = vi.spyOn(messageWindows, "notifyMailChanged").mockResolvedValue();

    render(MessageWindow, { props: { ref: refA, onclose: vi.fn() } });
    await vi.waitFor(() => expect(setFlag).toHaveBeenCalledWith([refA], "seen", false));
    expect(notify).not.toHaveBeenCalled();

    await fromMore(t("reader.mark"));
    expect(await screen.findByRole("menuitem", { name: t("messageList.menu.markRead") })).toBeTruthy();

    await vi.advanceTimersByTimeAsync(2000);
    await vi.waitFor(() => expect(setFlag).toHaveBeenCalledWith([refA], "seen", true));
    expect(notify).toHaveBeenCalledWith(refA.accountId, refA.folder);
  });

  it("Mark as unread then Show images keeps the message unread and does not emit mail:changed", async () => {
    vi.spyOn(mail, "loadAccounts").mockResolvedValue();
    vi.spyOn(mail, "loadFolders").mockResolvedValue([]);
    vi.spyOn(api, "getMessage")
      .mockResolvedValueOnce(makeDetail({ seen: true, remoteImages: "blocked" }))
      .mockResolvedValueOnce(makeDetail({ seen: true, remoteImages: "shown" }));
    const setFlag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    const notify = vi.spyOn(messageWindows, "notifyMailChanged").mockResolvedValue();

    render(MessageWindow, { props: { ref: refA, onclose: vi.fn() } });
    const replyBtn = await screen.findByRole("button", { name: t("compose.title.reply") });
    await vi.waitFor(() => expect((replyBtn as HTMLButtonElement).disabled).toBe(false));

    await fromMore(t("reader.mark"));
    await fireEvent.click(await screen.findByRole("menuitem", { name: t("common.markAsUnread") }));
    await vi.waitFor(() => expect(setFlag).toHaveBeenCalledWith([refA], "seen", false));
    notify.mockClear();
    setFlag.mockClear();

    const showImagesBtn = await screen.findByRole("button", { name: t("common.showImages") });
    await fireEvent.click(showImagesBtn);
    await vi.waitFor(() => expect(api.getMessage).toHaveBeenCalledWith(refA, true));

    expect(notify).not.toHaveBeenCalled();
    expect(setFlag).toHaveBeenCalledWith([refA], "seen", false);

    await fromMore(t("reader.mark"));
    expect(await screen.findByRole("menuitem", { name: t("messageList.menu.markRead") })).toBeTruthy();
  });

  it("failed cross-account move keeps the window open and reports an error toast", async () => {
    vi.spyOn(mail, "loadAccounts").mockResolvedValue();
    mail.accounts.items = [
      { id: "acc-1", email: "one@example.com", username: "one@example.com", displayName: "One" } as never,
      { id: "acc-2", email: "two@example.com", username: "two@example.com", displayName: "Two" } as never,
    ];
    mail.accounts.folders = {
      "acc-1": [{ path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true }],
      "acc-2": [{ path: "CustomBox", name: "CustomBox", delimiter: "/", role: null, selectable: true }],
    };
    vi.spyOn(mail, "loadFolders").mockResolvedValue(mail.accounts.folders["acc-1"]);
    vi.spyOn(api, "getMessage").mockResolvedValue(makeDetail({ seen: true }));
    vi.spyOn(api, "moveAcrossAccounts").mockResolvedValue([{ uid: refA.uid, status: "failed" }]);
    const onclose = vi.fn();

    render(MessageWindow, { props: { ref: refA, onclose } });
    const replyBtn = await screen.findByRole("button", { name: t("compose.title.reply") });
    await vi.waitFor(() => expect((replyBtn as HTMLButtonElement).disabled).toBe(false));

    await fromMore(t("reader.moveToFolder"));
    const targetItem = await screen.findByRole("menuitem", { name: "CustomBox" });
    await fireEvent.click(targetItem);

    await vi.waitFor(() => expect(api.moveAcrossAccounts).toHaveBeenCalledWith([refA], "acc-2", "CustomBox"));
    expect(onclose).not.toHaveBeenCalled();
    expect(toasts.items.some((toast) => toast.kind === "error")).toBe(true);
  });

  it("rejected cross-account move keeps the window open and reports an error toast", async () => {
    vi.spyOn(mail, "loadAccounts").mockResolvedValue();
    mail.accounts.items = [
      { id: "acc-1", email: "one@example.com", username: "one@example.com", displayName: "One" } as never,
      { id: "acc-2", email: "two@example.com", username: "two@example.com", displayName: "Two" } as never,
    ];
    mail.accounts.folders = {
      "acc-1": [{ path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true }],
      "acc-2": [{ path: "CustomBox", name: "CustomBox", delimiter: "/", role: null, selectable: true }],
    };
    vi.spyOn(mail, "loadFolders").mockResolvedValue(mail.accounts.folders["acc-1"]);
    vi.spyOn(api, "getMessage").mockResolvedValue(makeDetail({ seen: true }));
    vi.spyOn(api, "moveAcrossAccounts").mockRejectedValue(new Error("Network down"));
    const onclose = vi.fn();

    render(MessageWindow, { props: { ref: refA, onclose } });
    const replyBtn = await screen.findByRole("button", { name: t("compose.title.reply") });
    await vi.waitFor(() => expect((replyBtn as HTMLButtonElement).disabled).toBe(false));

    await fromMore(t("reader.moveToFolder"));
    const targetItem = await screen.findByRole("menuitem", { name: "CustomBox" });
    await fireEvent.click(targetItem);

    await vi.waitFor(() => expect(api.moveAcrossAccounts).toHaveBeenCalledWith([refA], "acc-2", "CustomBox"));
    expect(onclose).not.toHaveBeenCalled();
    expect(toasts.items.some((toast) => toast.kind === "error")).toBe(true);
  });
});

describe("MessageWindow local .eml read-only mode", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    toasts.items.splice(0);
  });

  it("loads via getLocalEml, hides server actions, blocks remote images, and releases on unmount", async () => {
    const localId = "550e8400-e29b-41d4-a716-446655440000";
    const getLocalEml = vi.spyOn(api, "getLocalEml").mockResolvedValue({
      localId,
      fileName: "contract.eml",
      message: makeDetail({
        accountId: "__local__",
        folder: "LOCAL",
        subject: "Signed contract",
        remoteImages: "blocked",
        attachments: [{ index: 0, filename: "terms.pdf", contentType: "application/pdf", size: 2048 }],
      }),
    });
    const closeLocalEml = vi.spyOn(api, "closeLocalEml").mockResolvedValue(null);
    const getMessage = vi.spyOn(api, "getMessage");
    const setFlag = vi.spyOn(api, "setFlag");
    const loadAccounts = vi.spyOn(mail, "loadAccounts");

    const { unmount } = render(MessageWindow, {
      props: {
        localEmlId: localId,
        onclose: vi.fn(),
      },
    });

    expect(await screen.findByText("Signed contract")).toBeTruthy();
    expect(screen.getByText("contract.eml")).toBeTruthy();
    expect(screen.getByText(t("reader.localEmlBadge"))).toBeTruthy();
    expect(screen.getByText(t("reader.imagesLocalBlocked"))).toBeTruthy();
    expect(screen.getByText("terms.pdf")).toBeTruthy();

    // Server-only actions and remote image override buttons must not exist in local .eml mode.
    expect(screen.queryByRole("button", { name: t("compose.title.reply") })).toBeNull();
    expect(screen.queryByRole("button", { name: t("compose.title.forward") })).toBeNull();
    expect(screen.queryByRole("button", { name: t("common.delete") })).toBeNull();
    expect(screen.queryByRole("button", { name: t("common.archive") })).toBeNull();
    expect(screen.queryByRole("button", { name: t("common.move") })).toBeNull();
    expect(screen.queryByRole("button", { name: t("common.showImages") })).toBeNull();
    expect(screen.queryByRole("button", { name: t("reader.openAttachment", { name: "terms.pdf" }) })).toBeNull();
    expect(screen.queryByRole("button", { name: t("reader.saveAttachment", { name: "terms.pdf" }) })).toBeNull();

    expect(getLocalEml).toHaveBeenCalledWith(localId);
    expect(getMessage).not.toHaveBeenCalled();
    expect(setFlag).not.toHaveBeenCalled();
    expect(loadAccounts).not.toHaveBeenCalled();

    unmount();
    expect(closeLocalEml).toHaveBeenCalledWith(localId);
  });
});
