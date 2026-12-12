import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { takeHandoff } from "./compose-handoff";
import { emptyDraft } from "./format";
import { startPendingSend, type PendingSendInput } from "./pending-send";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_MS } from "./undo-send";
import type { DraftRef } from "./types";
import { detailOf, resetStore } from "./test-support";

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

const begin = (...args: Parameters<typeof startPendingSend>) => startPendingSend(...args)!;

let send: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  vi.useFakeTimers();
  vi.restoreAllMocks();
  resetStore(mail);
  mail.composer.reset();
  takeHandoff();
  toasts.items.splice(0);
  send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
  vi.spyOn(api, "saveDraft").mockRejectedValue(new Error("Drafts down"));
});
afterEach(() => vi.useRealTimers());

describe("a send waiting out its undo window", () => {
  it("still goes out when the composer is gone, and the undo toast stays for its whole window", async () => {
    const pending = begin(input());
    pending.detach();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS - 1500);
    expect(toasts.items.some((t) => t.action?.label === "Undo")).toBe(true);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(await pending.result).toBe("sent");
    expect(toasts.items.some((t) => t.action?.label === "Undo")).toBe(false);
    expect(mail.composer.draft).toBeNull();
  });

  it("Undo with no composer reopens the message from memory, whatever happens to Drafts", async () => {
    const pending = begin(input());
    pending.detach();
    toasts.items.find((t) => t.action?.label === "Undo")!.action!.run();
    expect(await pending.result).toBe("cancelled");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    expect(send).not.toHaveBeenCalled();
    expect(api.saveDraft).not.toHaveBeenCalled();
    expect(mail.composer.draft).toMatchObject({ mode: "reply", to: "x@y.z", cc: "c@y.z", bcc: "b@y.z", subject: "Re: Plan", resume: null, source: { uid: 3 } });
    expect(takeHandoff()).toMatchObject({
      html: "<p>ok</p>", identityId: "id-1", signatureId: "sig", signatureTouched: true, showCcBcc: true, savedKey: null,
      files: [{ path: "C:/f.txt", name: "f.txt", size: 4 }],
    });
  });

  it("a failure after the composer is gone reports the error and reopens the message", async () => {
    send.mockRejectedValue(new Error("boom"));
    const pending = begin(input({ saved: draftRef(4) }));
    pending.detach();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(pending.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(toasts.items.some((t) => t.kind === "error" && t.message.includes("Could not send the message") && t.message.includes("open again"))).toBe(true);
    expect(mail.composer.draft).toMatchObject({ subject: "Re: Plan" });
    expect(takeHandoff()).toMatchObject({ html: "<p>ok</p>", saved: draftRef(4) });
  });

  it("with another composer open the message waits for it, then opens; it is never dropped", async () => {
    mail.composer.openModal({ ...emptyDraft("a"), subject: "Other" });
    const pending = begin(input());
    pending.detach();
    pending.cancel();
    await pending.result;
    await vi.advanceTimersByTimeAsync(0);
    expect(mail.composer.draft?.subject).toBe("Other");
    expect(mail.composer.queue).toHaveLength(1);
    expect(toasts.items.some((t) => t.message.includes("will open when you close this one"))).toBe(true);
    mail.closeCompose();
    expect(mail.composer.draft?.subject).toBe("Re: Plan");
    expect(mail.composer.queue).toHaveLength(0);
  });

  it("while the composer is still there, Undo and failures are left to it", async () => {
    const pending = begin(input());
    pending.cancel();
    expect(await pending.result).toBe("cancelled");
    send.mockRejectedValue(new Error("boom"));
    const second = begin(input());
    const failed = expect(second.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await failed;
    expect(mail.composer.draft).toBeNull();
  });

  it("two sends in flight do not interfere", async () => {
    const one = begin(input());
    const two = begin(input());
    one.detach();
    two.cancel();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    expect(send).toHaveBeenCalledTimes(1);
    expect(await one.result).toBe("sent");
    expect(await two.result).toBe("cancelled");
  });

  it("dispatches from the snapshot with its final draft; a hanging saveDraft/getDraft cannot delay it", async () => {
    const save = vi.spyOn(api, "saveDraft").mockReturnValue(new Promise(() => {}));
    const get = vi.spyOn(api, "getDraft").mockReturnValue(new Promise(() => {}));
    const pending = begin(input({ saved: draftRef(9) }));
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][4]).toEqual(draftRef(9));
    expect(await pending.result).toBe("sent");
    expect(save).not.toHaveBeenCalled();
    expect(get).not.toHaveBeenCalled();
  });

  it("Undo after the composer is gone restores at once from memory, awaiting no IMAP call", async () => {
    const imap = [
      vi.spyOn(api, "saveDraft").mockReturnValue(new Promise(() => {})),
      vi.spyOn(api, "getDraft").mockReturnValue(new Promise(() => {})),
      vi.spyOn(api, "deleteDraft").mockReturnValue(new Promise(() => {})),
    ];
    const pending = begin(input({ saved: draftRef(4) }));
    pending.detach();
    pending.cancel();
    await pending.result;
    expect(mail.composer.draft).toMatchObject({ subject: "Re: Plan" });
    expect(takeHandoff()).toMatchObject({ saved: draftRef(4), html: "<p>ok</p>" });
    expect(imap.every((m) => m.mock.calls.length === 0)).toBe(true);
  });

  it("a failed send after the composer is gone restores with the uncertain-delivery warning; a plain Undo does not", async () => {
    send.mockRejectedValue(new Error("boom"));
    const failed = begin(input({ saved: draftRef(4) }));
    failed.detach();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(failed.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(takeHandoff()).toMatchObject({ uncertain: true, saved: draftRef(4) });
    mail.composer.reset();
    const undone = begin(input());
    undone.detach();
    undone.cancel();
    await undone.result;
    expect(takeHandoff()?.uncertain).toBeUndefined();
  });

  it("an uncertain failure with another composer open is queued with its warning", async () => {
    send.mockRejectedValue(new Error("boom"));
    mail.composer.openModal({ ...emptyDraft("a"), subject: "Other" });
    const pending = begin(input());
    pending.detach();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(pending.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(mail.composer.queue).toHaveLength(1);
    expect(mail.composer.queue[0].handoff.uncertain).toBe(true);
  });
});

describe("a draft whose send is pending", () => {
  it("cannot be opened again; the message is refused with a toast, and opens once the send is undone", async () => {
    const getDraft = vi.spyOn(api, "getDraft").mockRejectedValue(new Error("not reached"));
    const pending = begin(input({ saved: draftRef(4) }));
    await mail.resumeDraft(draftRef(4));
    expect(getDraft).not.toHaveBeenCalled();
    expect(mail.composer.draft).toBeNull();
    expect(toasts.items.some((t) => t.message === "This message is being sent.")).toBe(true);
    // The draft the flush left is held too.
    pending.cancel();
    await pending.result;
    await mail.resumeDraft(draftRef(4));
    expect(getDraft).toHaveBeenCalledTimes(1);
  });

  it("is claimed synchronously, and released when the send succeeds or fails", async () => {
    const getDraft = vi.spyOn(api, "getDraft").mockRejectedValue(new Error("opened"));
    const ok = begin(input({ saved: draftRef(9) }));
    await mail.resumeDraft(draftRef(9));
    expect(getDraft).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await ok.result;
    await mail.resumeDraft(draftRef(9));
    expect(getDraft).toHaveBeenCalledTimes(1);
    send.mockRejectedValue(new Error("boom"));
    const bad = begin(input({ saved: draftRef(8) }));
    const failed = expect(bad.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await failed;
    await mail.resumeDraft(draftRef(8));
    expect(getDraft).toHaveBeenCalledTimes(2);
  });

  it("is refused when the claim is made while its fetch is in flight", async () => {
    let finish!: (d: never) => void;
    const getDraft = vi.spyOn(api, "getDraft").mockReturnValue(new Promise((resolve) => { finish = resolve as never; }));
    const opening = mail.resumeDraft(draftRef(12));
    const pending = begin(input({ saved: draftRef(12) }));
    finish({ message: { to: [], cc: [], references: [], attachments: [], html: "", subject: "" }, bcc: [], inReplyTo: null } as never);
    await opening;
    expect(getDraft).toHaveBeenCalledTimes(1);
    expect(mail.composer.draft).toBeNull();
    expect(toasts.items.some((t) => t.message === "This message is being sent.")).toBe(true);
    pending.cancel();
  });

  it("an unrelated draft opens as before", async () => {
    const getDraft = vi.spyOn(api, "getDraft").mockRejectedValue(new Error("opened"));
    begin(input({ saved: draftRef(4) })).cancel();
    const other = begin(input({ saved: draftRef(6) }));
    await mail.resumeDraft(draftRef(5));
    other.cancel();
    expect(getDraft).toHaveBeenCalledTimes(1);
  });

  it("Undo after an inline composer closed reopens inline while the reader still shows that message, and falls back to modal when the host is gone", async () => {
    const source = { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3 };
    // Reader is showing the replied-to message: Undo reopens inline.
    mail.reader.openKey = JSON.stringify(["a", "INBOX", 1, 3]);
    mail.reader.openRef = source;
    mail.reader.detail = detailOf(source, { subject: "Plan" });
    const inlineSend = begin(input({ inline: true }));
    inlineSend.detach();
    inlineSend.cancel();
    await inlineSend.result;
    expect(mail.composer.draft).toMatchObject({ subject: "Re: Plan" });
    expect(mail.composer.inline).toBe(true);
    expect(takeHandoff()).toMatchObject({ html: "<p>ok</p>" });

    // Reader switched to a different message: Undo falls back to modal.
    mail.composer.reset();
    const other = { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 99 };
    mail.reader.openKey = JSON.stringify(["a", "INBOX", 1, 99]);
    mail.reader.openRef = other;
    mail.reader.detail = detailOf(other, { subject: "Other" });
    const switchedSend = begin(input({ inline: true }));
    switchedSend.detach();
    switchedSend.cancel();
    await switchedSend.result;
    expect(mail.composer.draft).toMatchObject({ subject: "Re: Plan" });
    expect(mail.composer.inline).toBe(false);
    expect(takeHandoff()).toMatchObject({ html: "<p>ok</p>" });

    // Reader closed: Undo falls back to modal.
    mail.composer.reset();
    mail.closeReader();
    const closedSend = begin(input({ inline: true }));
    closedSend.detach();
    closedSend.cancel();
    await closedSend.result;
    expect(mail.composer.draft).toMatchObject({ subject: "Re: Plan" });
    expect(mail.composer.inline).toBe(false);
    expect(takeHandoff()).toMatchObject({ html: "<p>ok</p>" });
  });
});
