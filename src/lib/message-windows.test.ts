// @vitest-environment happy-dom
import { render, fireEvent, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import messageCapRaw from "../../src-tauri/capabilities/message.json?raw";
import defaultCapRaw from "../../src-tauri/capabilities/default.json?raw";
import { api } from "./api";
import MessageRow from "./components/MessageRow.svelte";
import MessageWindow from "./components/MessageWindow.svelte";
import { t } from "./i18n";
import { mail } from "./store.svelte";
import {
  buildMessageRoute,
  clearMessageWindow,
  clearMessageWindows,
  findWindowShowingMessage,
  openMessageInWindow,
  parseMessageRoute,
  setMessageWindowRef,
} from "./message-windows";
import type { MessageRef } from "./types";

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
    await fireEvent.click(screen.getByRole("button", { name: t("compose.title.replyAll") }));
    await fireEvent.click(screen.getByRole("button", { name: t("compose.title.forward") }));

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
