import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { emptyDraft } from "./format";
import { startPendingSend, type PendingSendInput } from "./pending-send";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_MS } from "./undo-send";
import type { OutgoingMessage } from "./types";
import { resetStore } from "./test-support";

vi.mock("#lib/locale.svelte", () => ({ tr: (_en: string, es: string) => es, currentLocale: () => "es-419" }));

const message = { accountId: "a", to: ["x@y.z"], subject: "Re: Plan" } as unknown as OutgoingMessage;
const input = (): PendingSendInput => ({
  draft: { ...emptyDraft("a"), mode: "reply" },
  recipients: { to: ["x@y.z"], cc: [], bcc: [] },
  content: { html: "<p>ok</p>", text: "ok", attachments: [], forward: null },
  identityId: null,
  saved: null,
  message,
});

let send: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  vi.useFakeTimers();
  vi.restoreAllMocks();
  resetStore(mail);
  toasts.items.splice(0);
  send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
  vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
  vi.spyOn(mail, "draftsChanged").mockResolvedValue(undefined);
  vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: null, previousRemoved: false });
});
afterEach(() => vi.useRealTimers());

describe("a send waiting out its undo window", () => {
  it("still goes out when the composer is gone, and the undo toast stays for its whole window", async () => {
    const pending = startPendingSend(input());
    pending.detach();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS - 1500);
    expect(toasts.items.some((t) => t.action?.label === "Deshacer")).toBe(true);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(await pending.result).toBe("sent");
    expect(toasts.items.some((t) => t.action?.label === "Deshacer")).toBe(false);
    expect(api.saveDraft).not.toHaveBeenCalled();
  });

  it("only the Undo in the toast cancels it, and with no composer the message comes back as a draft", async () => {
    vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: { accountId: "a", folder: "Drafts", uidValidity: 1, uid: 4 }, previousRemoved: false } as never);
    const resume = vi.spyOn(mail, "resumeDraft").mockResolvedValue(undefined);
    const pending = startPendingSend(input());
    pending.detach();
    toasts.items.find((t) => t.action?.label === "Deshacer")!.action!.run();
    expect(await pending.result).toBe("cancelled");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    expect(send).not.toHaveBeenCalled();
    expect(api.saveDraft).toHaveBeenCalledExactlyOnceWith(message, null);
    expect(resume).toHaveBeenCalledTimes(1);
  });

  it("a failure after the composer is gone shows the error and keeps the message in Drafts", async () => {
    send.mockRejectedValue(new Error("boom"));
    const pending = startPendingSend(input());
    pending.detach();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(pending.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(api.saveDraft).toHaveBeenCalledExactlyOnceWith(message, null);
    expect(toasts.items.some((t) => t.kind === "error" && t.message.includes("Se conservó en Borradores."))).toBe(true);
  });

  it("while the composer is still there, Undo and failures are left to it (nothing is saved here)", async () => {
    const pending = startPendingSend(input());
    pending.cancel();
    expect(await pending.result).toBe("cancelled");
    send.mockRejectedValue(new Error("boom"));
    const second = startPendingSend(input());
    const failed = expect(second.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await failed;
    expect(api.saveDraft).not.toHaveBeenCalled();
  });

  it("two sends in flight do not interfere", async () => {
    const one = startPendingSend(input());
    const two = startPendingSend(input());
    one.detach();
    two.cancel();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    expect(send).toHaveBeenCalledTimes(1);
    expect(await one.result).toBe("sent");
    expect(await two.result).toBe("cancelled");
  });
});
