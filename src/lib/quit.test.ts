// Tray Quit never abandons a pending send: pending sends are dispatched at once, and the app quits only
// after all of them went out (quit_app); a failure keeps it open (cancel_quit) with the message restored.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const core = vi.hoisted(() => ({ invoke: vi.fn(async () => undefined) }));
vi.mock("@tauri-apps/api/core", () => core);
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

import { connectShell, finishAndQuit, type ShellMail } from "./app-shell";
import { takeHandoff } from "./compose-handoff";
import { emptyDraft } from "./format";
import { claimSend, isSendPending } from "./pending-registry";
import { finishPendingSends, startPendingSend, type PendingSendInput } from "./pending-send";
import { mail } from "./store.svelte";
import { resetStore } from "./test-support";
import { toasts } from "./toast.svelte";
import { createUndoSend, UNDO_SEND_MS } from "./undo-send";
import type { DraftRef } from "./types";

const ref = (uid: number): DraftRef => ({ accountId: "a", folder: "Drafts", uidValidity: 1, uid });
const input = (extra: Partial<PendingSendInput> = {}): PendingSendInput => ({
  draft: { ...emptyDraft("a"), to: "x@y.z", subject: "Hi" },
  recipients: { to: ["x@y.z"], cc: [], bcc: [] },
  content: { html: "<p>ok</p>", text: "ok", attachments: [], forward: null },
  identityId: null,
  saved: null,
  restore: { files: [], forwarded: [], signatureId: "", signatureTouched: false, showCcBcc: false },
  ...extra,
});

const begin = (...args: Parameters<typeof startPendingSend>) => startPendingSend(...args)!;

let send: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  vi.useFakeTimers();
  vi.restoreAllMocks();
  core.invoke.mockClear();
  resetStore(mail);
  mail.unsent = [];
  mail.compose = null;
  takeHandoff();
  toasts.items.splice(0);
  send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
});
afterEach(() => vi.useRealTimers());

const undoToasts = () => toasts.items.filter((t) => t.action?.label === "Undo");

describe("quit with pending sends", () => {
  it("one pending send is dispatched at once (toast closed) and quit_app is called only after it succeeded", async () => {
    let finish!: () => void;
    send.mockImplementation(() => new Promise<void>((resolve) => { finish = resolve; }));
    begin(input());
    expect(undoToasts()).toHaveLength(1);
    const quitting = finishAndQuit();
    await vi.advanceTimersByTimeAsync(0);
    expect(send).toHaveBeenCalledTimes(1);
    expect(undoToasts()).toHaveLength(0);
    expect(core.invoke).not.toHaveBeenCalled();
    finish();
    await quitting;
    expect(core.invoke).toHaveBeenCalledExactlyOnceWith("quit_app");
  });

  it("two pending sends are both dispatched immediately; quit_app waits for both", async () => {
    const finishers: (() => void)[] = [];
    send.mockImplementation(() => new Promise<void>((resolve) => { finishers.push(resolve); }));
    begin(input());
    begin(input({ saved: ref(5) }));
    const quitting = finishAndQuit();
    await vi.advanceTimersByTimeAsync(0);
    expect(send).toHaveBeenCalledTimes(2);
    finishers[0]();
    await vi.advanceTimersByTimeAsync(0);
    expect(core.invoke).not.toHaveBeenCalled();
    finishers[1]();
    await quitting;
    expect(core.invoke).toHaveBeenCalledExactlyOnceWith("quit_app");
    expect(isSendPending(ref(5))).toBe(false);
  });

  it("a send already being delivered is waited for, not dispatched twice", async () => {
    let finish!: () => void;
    send.mockImplementation(() => new Promise<void>((resolve) => { finish = resolve; }));
    begin(input());
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    const quitting = finishAndQuit();
    await vi.advanceTimersByTimeAsync(0);
    expect(send).toHaveBeenCalledTimes(1);
    finish();
    await quitting;
    expect(core.invoke).toHaveBeenCalledExactlyOnceWith("quit_app");
  });

  it("with nothing pending, quit_app is called at once", async () => {
    await finishAndQuit();
    expect(core.invoke).toHaveBeenCalledExactlyOnceWith("quit_app");
  });

  it("a failing send does not quit: cancel_quit is called and the message is restored from memory", async () => {
    send.mockRejectedValue(new Error("boom"));
    const pending = begin(input());
    pending.detach();
    await finishAndQuit();
    expect(core.invoke).toHaveBeenCalledExactlyOnceWith("cancel_quit");
    expect(core.invoke).not.toHaveBeenCalledWith("quit_app");
    expect(mail.compose).toMatchObject({ subject: "Hi" });
    expect(takeHandoff()).toMatchObject({ uncertain: true });
  });

  it("one failure among two keeps the app open", async () => {
    send.mockResolvedValueOnce(undefined).mockRejectedValueOnce(new Error("boom"));
    begin(input()).detach();
    begin(input({ saved: ref(6) })).detach();
    expect(await finishPendingSends()).toBe(false);
  });

  it("the shell event runs the quit flow", async () => {
    let handlers: { quitRequested?: () => void } | undefined;
    const quit = vi.fn(async () => {});
    const shell = { accounts: [] } as unknown as ShellMail;
    await connectShell(shell, async (h) => { handlers = h; return () => {}; }, async () => () => {}, quit);
    handlers!.quitRequested!();
    expect(quit).toHaveBeenCalledOnce();
  });
});

describe("undo window flush", () => {
  it("flush dispatches now, once, and only while waiting", async () => {
    const transport = vi.fn(async () => {});
    const undo = createUndoSend(transport, 5000);
    const result = undo.start("m");
    expect(undo.flush()).toBe(true);
    expect(await result).toBe("sent");
    expect(transport).toHaveBeenCalledTimes(1);
    expect(undo.flush()).toBe(false);
    await vi.advanceTimersByTimeAsync(6000);
    expect(transport).toHaveBeenCalledTimes(1);
  });
});

describe("claimSend", () => {
  it("is an atomic check-and-set: a claimed draft is refused until released", () => {
    const first = claimSend(ref(9));
    expect(first).not.toBeNull();
    expect(claimSend(ref(9))).toBeNull();
    expect(claimSend(null)).not.toBeNull();
    first!.release();
    const again = claimSend(ref(9));
    expect(again).not.toBeNull();
    again!.release();
  });

  it("startPendingSend starts nothing for a claimed draft", () => {
    const held = claimSend(ref(9))!;
    expect(startPendingSend(input({ saved: ref(9) }))).toBeNull();
    expect(undoToasts()).toHaveLength(0);
    held.release();
  });
});
