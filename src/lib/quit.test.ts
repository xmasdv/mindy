// Tray Quit refuses while a send is owned and never changes its normal undo or delivery lifecycle.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const core = vi.hoisted(() => ({ invoke: vi.fn(async (_name: string) => undefined) }));
vi.mock("@tauri-apps/api/core", () => core);
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

import { connectShell, finishAndQuit, type ShellMail } from "./app-shell";
import { takeHandoff } from "./compose-handoff";
import { emptyDraft } from "./format";
import { claimSend } from "./pending-registry";
import { startPendingSend, type PendingSendInput, type SendSource } from "./pending-send";
import { mail } from "./store.svelte";
import { resetStore } from "./test-support";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_MS } from "./undo-send";
import type { DraftRef } from "./types";

const ref = (uid: number): DraftRef => ({ accountId: "a", folder: "Drafts", uidValidity: 1, uid });
const input = (extra: Partial<PendingSendInput> = {}): PendingSendInput => ({
  draft: { ...emptyDraft("a"), to: "x@y.z", subject: "Hi" },
  recipients: { to: ["x@y.z"], cc: [], bcc: [] },
  body: { html: "<p>ok</p>", text: "ok" },
  identityId: null,
  saved: null,
  source: Promise.resolve({ saved: extra.saved ?? null, forward: null, files: [], forwarded: [], stale: false } satisfies SendSource),
  restore: { signatureId: "", signatureTouched: false, showCcBcc: false },
  ...extra,
});

const begin = (...args: Parameters<typeof startPendingSend>) => startPendingSend(...args)!;

let send: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  vi.useFakeTimers();
  vi.restoreAllMocks();
  core.invoke.mockClear();
  resetStore(mail);
  mail.composer.reset();
  takeHandoff();
  toasts.items.splice(0);
  send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
});
afterEach(() => vi.useRealTimers());

const undoToasts = () => toasts.items.filter((t) => t.action?.label === "Undo");

describe("quit with pending sends", () => {
  it("refuses quit while the send still waits for the save in flight, and lets it go once that send is undone", async () => {
    let finish!: (s: SendSource) => void;
    const pending = begin(input({ source: new Promise<SendSource>((resolve) => { finish = resolve; }) }));
    await finishAndQuit();
    expect(core.invoke).toHaveBeenCalledWith("cancel_quit");
    expect(core.invoke).not.toHaveBeenCalledWith("quit_app");
    pending.cancel();
    await pending.result;
    // Still blocked while the in-flight save has not settled and reopened the message yet.
    await finishAndQuit();
    expect(core.invoke).not.toHaveBeenCalledWith("quit_app");
    finish({ saved: null, forward: null, files: [], forwarded: [], stale: false });
    await vi.advanceTimersByTimeAsync(0);
    await finishAndQuit();
    expect(core.invoke).toHaveBeenCalledWith("quit_app");
  });

  it("keeps the undo window and warns without dispatching or scheduling exit", async () => {
    const pending = begin(input());
    await finishAndQuit();
    expect(core.invoke).toHaveBeenCalledWith("cancel_quit");
    expect(core.invoke).not.toHaveBeenCalledWith("quit_app");
    expect(send).not.toHaveBeenCalled();
    expect(undoToasts()).toHaveLength(1);
    expect(toasts.items.some((t) => /5 seconds/.test(t.message))).toBe(true);
    expect(pending.cancel()).toBe(true);
    await pending.result;
    await vi.advanceTimersByTimeAsync(15000);
    expect(core.invoke).not.toHaveBeenCalledWith("quit_app");
  });

  it("continues refusing quit while delivery is stalled, then exits only on retry", async () => {
    let finish!: () => void;
    send.mockImplementation(() => new Promise<void>((resolve) => { finish = resolve; }));
    const pending = begin(input());
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await finishAndQuit();
    await vi.advanceTimersByTimeAsync(15000);
    await finishAndQuit();
    expect(core.invoke).not.toHaveBeenCalledWith("quit_app");
    expect(send).toHaveBeenCalledTimes(1);
    finish();
    await pending.result;
    await vi.advanceTimersByTimeAsync(0);
    await finishAndQuit();
    expect(core.invoke).toHaveBeenCalledWith("quit_app");
  });

  it("a rejected detached send restores the message without automatically exiting", async () => {
    const restore = vi.spyOn(mail, "restoreUnsent").mockImplementation(() => {});
    send.mockRejectedValue(new Error("boom"));
    const pending = begin(input());
    await finishAndQuit();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await pending.result.catch(() => {});
    expect(restore).toHaveBeenCalledWith(expect.objectContaining({
      draft: expect.objectContaining({ subject: "Hi" }),
      handoff: expect.objectContaining({ uncertain: true }),
    }));
    expect(core.invoke).not.toHaveBeenCalledWith("quit_app");
  });

  it("with nothing pending, quit_app is called at once", async () => {
    await finishAndQuit();
    expect(core.invoke).toHaveBeenCalledWith("quit_app");
  });

  it("the shell event runs the quit flow", async () => {
    let handlers: { quitRequested?: () => void } | undefined;
    const quit = vi.fn(async () => {});
    const shell = { accounts: { items: [] } } as unknown as ShellMail;
    await connectShell(shell, async (h) => { handlers = h; return () => {}; }, async () => () => {}, quit);
    handlers!.quitRequested!();
    expect(quit).toHaveBeenCalledOnce();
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
