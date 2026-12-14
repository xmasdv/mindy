import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import composeCaps from "../../src-tauri/capabilities/compose.json";
import defaultCaps from "../../src-tauri/capabilities/default.json";
import updaterCaps from "../../src-tauri/capabilities/updater.json";
import layoutSource from "../routes/+layout.svelte?raw";
import composePageSource from "../routes/compose/+page.svelte?raw";
import { api } from "./api";
import { finishAndQuit } from "./app-shell";
import {
  clearComposeWindows,
  createHandoffId,
  findWindowEditingDraft,
  handleHandoffSend,
  prepareComposeWindowsForQuit,
  receiveHandoffSend,
  sendHandoffWithAck,
  setComposeWindowDraft,
  type HandoffAckPayload,
  type HandoffSendPayload,
  type QuitReadyPayload,
} from "./compose-windows";
import { emptyDraft } from "./format";
import { isSendBusy } from "./pending-send";
import { mail } from "./store.svelte";
import { resetStore } from "./test-support";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_MS } from "./undo-send";
import type { Account, DraftRef } from "./types";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = { id: "acc-1", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;

function samplePayload(saved: DraftRef | null = null, handoffId = createHandoffId()): HandoffSendPayload {
  const draft = emptyDraft(account.id);
  draft.to = "bob@example.com";
  draft.subject = "From compose window";
  return {
    handoffId,
    draft,
    recipients: { to: ["bob@example.com"], cc: [], bcc: [] },
    body: { html: "<p>Hello</p>", text: "Hello" },
    identityId: null,
    saved,
    source: {
      saved,
      forward: null,
      files: [],
      forwarded: [],
      stale: false,
    },
    restore: {
      signatureId: "",
      signatureTouched: false,
      showCcBcc: false,
    },
  };
}

describe("compose window capabilities & route isolation", () => {
  it("grants compose-* allow-destroy in compose.json, keeps main without destroy/focus perms, and keeps updater main-only", () => {
    expect(composeCaps.windows).toEqual(["compose-*"]);
    expect(composeCaps.permissions).toContain("core:window:allow-destroy");
    expect(composeCaps.permissions).not.toContain("updater:allow-check");
    expect(composeCaps.permissions).not.toContain("core:resources:allow-close");

    expect(defaultCaps.windows).toEqual(["main"]);
    expect(defaultCaps.permissions).not.toContain("core:window:allow-destroy");
    expect(defaultCaps.permissions).not.toContain("core:window:allow-show");
    expect(defaultCaps.permissions).not.toContain("core:window:allow-unminimize");
    expect(defaultCaps.permissions).not.toContain("core:window:allow-set-focus");

    expect(updaterCaps.windows).toEqual(["main"]);

    expect(composePageSource).toContain("api.focusComposeWindow");
    expect(composePageSource).not.toContain("win.show(");
    expect(composePageSource).not.toContain("win.unminimize(");
    expect(composePageSource).not.toContain("win.setFocus(");
  });

  it("registers the quit listener before awaiting loadAccounts and handles no-account boot", () => {
    const quitListenIdx = composePageSource.indexOf("COMPOSE_QUIT_REQUESTED");
    const loadAccountsIdx = composePageSource.indexOf("await mail.loadAccounts()");
    expect(quitListenIdx).toBeGreaterThan(-1);
    expect(loadAccountsIdx).toBeGreaterThan(-1);
    expect(quitListenIdx).toBeLessThan(loadAccountsIdx);
  });

  it("guards updater startup in +layout.svelte away from /compose", () => {
    expect(layoutSource).toContain('!window.location.pathname.startsWith("/compose")');
    expect(layoutSource).toContain("updates.start()");
  });

  it("bootstraps /compose without mail.init()", () => {
    expect(composePageSource).toContain("mail.loadAccounts()");
    expect(composePageSource).toContain("mail.ensureSignatures()");
    expect(composePageSource).not.toContain("mail.init(");
  });
});

describe("cross-window send handoff and quit guard", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.restoreAllMocks();
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    toasts.items.splice(0);
    resetStore(mail);
    mail.accounts.items = [account];
    clearComposeWindows();
  });

  afterEach(() => {
    vi.useRealTimers();
    clearComposeWindows();
  });

  it("owns the handed-off send in main, blocks quit while pending, and reopens on undo", async () => {
    const handle = receiveHandoffSend(samplePayload());
    expect(handle).not.toBeNull();
    expect(isSendBusy()).toBe(true);

    // Quit must be refused while the handed-off send is in its undo window.
    await finishAndQuit(async () => true);
    expect(invokeMock).toHaveBeenCalledWith("cancel_quit");
    expect(invokeMock).not.toHaveBeenCalledWith("quit_app");

    // Undo cancels the send and reopens the message as a modal composer in main.
    expect(handle!.cancel()).toBe(true);
    await expect(handle!.result).resolves.toBe("cancelled");
    await vi.runAllTimersAsync();
    expect(mail.composer.draft).not.toBeNull();
    expect(mail.composer.draft?.subject).toBe("From compose window");
    expect(mail.composer.inline).toBe(false);
    expect(isSendBusy()).toBe(false);
  });

  it("reopens in main if a handed-off send fails during delivery", async () => {
    vi.spyOn(mail, "ensureRole").mockResolvedValue(true);
    vi.spyOn(api, "sendMessage").mockRejectedValue(new Error("SMTP down"));

    const handle = receiveHandoffSend(samplePayload());
    expect(handle).not.toBeNull();

    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(handle!.result).rejects.toThrow("SMTP down");
    await vi.runAllTimersAsync();

    expect(mail.composer.draft).not.toBeNull();
    expect(mail.composer.draft?.subject).toBe("From compose window");
    expect(isSendBusy()).toBe(false);
  });

  it("refuses quit when a compose window cannot close", async () => {
    let onReadyCb: ((p: QuitReadyPayload) => void) | undefined;
    const quitPromise = prepareComposeWindowsForQuit(
      async () => ["compose-1"],
      async (requestId) => {
        onReadyCb?.({ requestId, windowLabel: "compose-1", ok: false });
      },
      async (onReady) => {
        onReadyCb = onReady;
        return () => {};
      },
    );

    await expect(quitPromise).resolves.toBe(false);

    // When a compose window refuses quit (and no send is busy in main), do not call cancel_quit
    // so show_main does not cover the compose window that just focused itself.
    await finishAndQuit(async () => false);
    expect(invokeMock).not.toHaveBeenCalledWith("cancel_quit");
    expect(invokeMock).not.toHaveBeenCalledWith("quit_app");
  });

  it("dedupes handoff sends by handoffId even when saved === null", async () => {
    const payload = samplePayload(null, "handoff-dup-1");
    const first = handleHandoffSend(payload);
    const second = handleHandoffSend(payload);

    expect(first.accepted).toBe(true);
    expect(first.handle).not.toBeNull();
    expect(second.accepted).toBe(true);
    expect(second.handle).toBeNull();

    expect(first.handle!.cancel()).toBe(true);
    await expect(first.handle!.result).resolves.toBe("cancelled");
    await vi.runAllTimersAsync();
  });

  it("rejects sendHandoffWithAck when main rejects or times out", async () => {
    const payload = samplePayload(null, "handoff-reject-1");
    let ackCb: ((p: HandoffAckPayload) => void) | undefined;
    await expect(
      sendHandoffWithAck(
        payload,
        async () => {
          ackCb?.({ handoffId: payload.handoffId, accepted: false, reason: "Sending in progress" });
        },
        async (onAck) => {
          ackCb = onAck;
          return () => {};
        },
      ),
    ).rejects.toThrow("Sending in progress");

    const timeoutPayload = samplePayload(null, "handoff-timeout-1");
    const promise = sendHandoffWithAck(
      timeoutPayload,
      async () => {},
      async () => () => {},
      100,
    );
    const rejection = expect(promise).rejects.toThrow();
    await vi.advanceTimersByTimeAsync(100);
    await rejection;
  });

  it("allows quit once all open compose windows save and close", async () => {
    let onReadyCb: ((p: QuitReadyPayload) => void) | undefined;
    let onClosedCb: ((label: string) => void) | undefined;
    const quitPromise = prepareComposeWindowsForQuit(
      async () => ["compose-1", "compose-2"],
      async (requestId) => {
        onReadyCb?.({ requestId, windowLabel: "compose-1", ok: true });
        onClosedCb?.("compose-2");
      },
      async (onReady, onClosed) => {
        onReadyCb = onReady;
        onClosedCb = onClosed;
        return () => {};
      },
    );

    await expect(quitPromise).resolves.toBe(true);

    await finishAndQuit(async () => true);
    expect(invokeMock).toHaveBeenCalledWith("quit_app");
  });

  it("tracks drafts edited in compose windows without duplicates", () => {
    const draft: DraftRef = { accountId: "acc-1", folder: "Drafts", uid: 9, uidValidity: 1 };
    setComposeWindowDraft("compose-3", draft);
    expect(findWindowEditingDraft(draft)).toBe("compose-3");
    setComposeWindowDraft("compose-3", null);
    expect(findWindowEditingDraft(draft)).toBeNull();
  });
});
