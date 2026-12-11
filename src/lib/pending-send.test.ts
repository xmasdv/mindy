import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { takeHandoff } from "./compose-handoff";
import { emptyDraft } from "./format";
import { startPendingSend, type PendingSendInput } from "./pending-send";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_MS } from "./undo-send";
import type { DraftRef } from "./types";
import { resetStore } from "./test-support";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const draftRef = (uid: number): DraftRef => ({ accountId: "a", folder: "Drafts", uidValidity: 1, uid });
const input = (extra: Partial<PendingSendInput> = {}): PendingSendInput => ({
  draft: { ...emptyDraft("a"), mode: "reply", to: "x@y.z", cc: "c@y.z", bcc: "b@y.z", subject: "Re: Plan", source: { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3 } },
  recipients: { to: ["x@y.z"], cc: ["c@y.z"], bcc: ["b@y.z"] },
  content: { html: "<p>ok</p>", text: "ok", attachments: [{ path: "C:/f.txt" }], forward: null },
  identityId: "id-1",
  saved: null,
  restore: { files: [{ path: "C:/f.txt", name: "f.txt", size: 4 }], forwarded: [], signatureId: "sig", signatureTouched: true, showCcBcc: true },
  ...extra,
});

let send: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  vi.useFakeTimers();
  vi.restoreAllMocks();
  resetStore(mail);
  mail.unsent = [];
  takeHandoff();
  toasts.items.splice(0);
  send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
  vi.spyOn(api, "saveDraft").mockRejectedValue(new Error("Drafts down"));
});
afterEach(() => vi.useRealTimers());

describe("a send waiting out its undo window", () => {
  it("still goes out when the composer is gone, and the undo toast stays for its whole window", async () => {
    const pending = startPendingSend(input());
    pending.detach();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS - 1500);
    expect(toasts.items.some((t) => t.action?.label === "Undo")).toBe(true);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(await pending.result).toBe("sent");
    expect(toasts.items.some((t) => t.action?.label === "Undo")).toBe(false);
    expect(mail.compose).toBeNull();
  });

  it("Undo with no composer reopens the message from memory, whatever happens to Drafts", async () => {
    const pending = startPendingSend(input());
    pending.detach();
    toasts.items.find((t) => t.action?.label === "Undo")!.action!.run();
    expect(await pending.result).toBe("cancelled");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    expect(send).not.toHaveBeenCalled();
    expect(api.saveDraft).not.toHaveBeenCalled();
    expect(mail.compose).toMatchObject({ mode: "reply", to: "x@y.z", cc: "c@y.z", bcc: "b@y.z", subject: "Re: Plan", resume: null, source: { uid: 3 } });
    expect(takeHandoff()).toMatchObject({
      html: "<p>ok</p>", identityId: "id-1", signatureId: "sig", signatureTouched: true, showCcBcc: true, savedKey: null,
      files: [{ path: "C:/f.txt", name: "f.txt", size: 4 }],
    });
  });

  it("a failure after the composer is gone reports the error and reopens the message", async () => {
    send.mockRejectedValue(new Error("boom"));
    const pending = startPendingSend(input({ saved: draftRef(4) }));
    pending.detach();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(pending.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(toasts.items.some((t) => t.kind === "error" && t.message.includes("Could not send the message") && t.message.includes("open again"))).toBe(true);
    expect(mail.compose).toMatchObject({ subject: "Re: Plan" });
    expect(takeHandoff()).toMatchObject({ html: "<p>ok</p>", saved: draftRef(4) });
  });

  it("with another composer open the message waits for it, then opens; it is never dropped", async () => {
    mail.compose = { ...emptyDraft("a"), subject: "Other" };
    const pending = startPendingSend(input());
    pending.detach();
    pending.cancel();
    await pending.result;
    await vi.advanceTimersByTimeAsync(0);
    expect(mail.compose?.subject).toBe("Other");
    expect(mail.unsent).toHaveLength(1);
    expect(toasts.items.some((t) => t.message.includes("will open when you close this one"))).toBe(true);
    mail.closeCompose();
    expect(mail.compose?.subject).toBe("Re: Plan");
    expect(mail.unsent).toHaveLength(0);
  });

  it("while the composer is still there, Undo and failures are left to it", async () => {
    const pending = startPendingSend(input());
    pending.cancel();
    expect(await pending.result).toBe("cancelled");
    send.mockRejectedValue(new Error("boom"));
    const second = startPendingSend(input());
    const failed = expect(second.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await failed;
    expect(mail.compose).toBeNull();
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

  it("removes the draft left by the last flush, and waits for that flush rather than using a stale reference", async () => {
    let flushed!: (ref: DraftRef) => void;
    const settled = new Promise<DraftRef | null>((resolve) => { flushed = resolve; });
    const pending = startPendingSend(input({ saved: draftRef(4), settled }));
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    expect(send).not.toHaveBeenCalled();
    flushed(draftRef(9));
    await vi.advanceTimersByTimeAsync(0);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][4]).toEqual(draftRef(9));
    expect(await pending.result).toBe("sent");
  });
});

describe("a draft whose send is pending", () => {
  it("cannot be opened again; the message is refused with a toast, and opens once the send is undone", async () => {
    const getDraft = vi.spyOn(api, "getDraft").mockRejectedValue(new Error("not reached"));
    const pending = startPendingSend(input({ saved: draftRef(4) }));
    await mail.resumeDraft(draftRef(4));
    expect(getDraft).not.toHaveBeenCalled();
    expect(mail.compose).toBeNull();
    expect(toasts.items.some((t) => t.message === "This message is being sent.")).toBe(true);
    // The draft the flush left is held too.
    pending.cancel();
    await pending.result;
    await mail.resumeDraft(draftRef(4));
    expect(getDraft).toHaveBeenCalledTimes(1);
  });

  it("is also held under the reference the flush produced", async () => {
    const getDraft = vi.spyOn(api, "getDraft").mockRejectedValue(new Error("not reached"));
    const pending = startPendingSend(input({ saved: draftRef(4), settled: Promise.resolve(draftRef(9)) }));
    await vi.advanceTimersByTimeAsync(0);
    await mail.resumeDraft(draftRef(9));
    expect(getDraft).not.toHaveBeenCalled();
    pending.cancel();
  });

  it("an unrelated draft opens as before", async () => {
    const getDraft = vi.spyOn(api, "getDraft").mockRejectedValue(new Error("opened"));
    startPendingSend(input({ saved: draftRef(4) })).cancel();
    const other = startPendingSend(input({ saved: draftRef(6) }));
    await mail.resumeDraft(draftRef(5));
    other.cancel();
    expect(getDraft).toHaveBeenCalledTimes(1);
  });
});
