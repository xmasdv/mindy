import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import * as composeWindows from "./compose-windows";
import { takeHandoff } from "./compose-handoff";
import { emptyDraft } from "./format";
import { beginClosing, endClosing, isSendBusy, startPendingSend, type PendingSendInput, type SendSource } from "./pending-send";
import { isSendPending } from "./pending-registry";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_MS } from "./undo-send";
import type { DraftRef } from "./types";
import { detailOf, resetStore } from "./test-support";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const draftRef = (uid: number): DraftRef => ({ accountId: "a", folder: "Drafts", uidValidity: 1, uid });
const files = [{ path: "C:/f.txt", name: "f.txt", size: 4 }];
/** What the composer's last save left behind, as it stands once that save has finished. */
const source = (saved: DraftRef | null, extra: Partial<SendSource> = {}): SendSource => ({ saved, forward: null, files, forwarded: [], stale: false, ...extra });
const input = (extra: Partial<PendingSendInput> = {}): PendingSendInput => {
  const saved = extra.saved ?? null;
  return {
    draft: { ...emptyDraft("a"), mode: "reply", to: "x@y.z", cc: "c@y.z", bcc: "b@y.z", subject: "Re: Plan", source: { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3 } },
    recipients: { to: ["x@y.z"], cc: ["c@y.z"], bcc: ["b@y.z"] },
    body: { html: "<p>ok</p>", text: "ok" },
    identityId: "id-1",
    saved,
    source: Promise.resolve(source(saved)),
    restore: { signatureId: "sig", signatureTouched: true, showCcBcc: true },
    ...extra,
  };
};

/** A source that is settled later by the test: the save still in flight. */
function pendingSource() {
  let finish!: (s: SendSource) => void;
  const promise = new Promise<SendSource>((resolve) => { finish = resolve; });
  return { promise, finish };
}

const begin = (...args: Parameters<typeof startPendingSend>) => startPendingSend(...args)!;

let send: ReturnType<typeof vi.spyOn>;
let openWindowHandoff: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  vi.useFakeTimers();
  vi.restoreAllMocks();
  resetStore(mail);
  mail.composer.reset();
  takeHandoff();
  toasts.items.splice(0);
  send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
  vi.spyOn(api, "saveDraft").mockRejectedValue(new Error("Drafts down"));
  openWindowHandoff = vi.spyOn(composeWindows, "openComposeWithHandoff").mockResolvedValue("compose-1");
});
afterEach(() => vi.useRealTimers());

describe("a send waiting out its undo window", () => {
  it("still goes out when the composer is gone, and the undo pill stays for its whole window", async () => {
    const pending = begin(input());
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS - 1500);
    expect(toasts.items.some((t) => t.action?.label === "Undo")).toBe(true);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(await pending.result).toBe("sent");
    expect(toasts.items.some((t) => t.action?.label === "Undo")).toBe(false);
    expect(mail.composer.draft).toBeNull();
  });

  it("Undo with no composer reopens the message in a compose window from memory, whatever happens to Drafts", async () => {
    const pending = begin(input());
    toasts.items.find((t) => t.action?.label === "Undo")!.action!.run();
    expect(await pending.result).toBe("cancelled");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    expect(send).not.toHaveBeenCalled();
    expect(api.saveDraft).not.toHaveBeenCalled();
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ mode: "reply", to: "x@y.z", cc: "c@y.z", bcc: "b@y.z", subject: "Re: Plan", resume: null, source: expect.objectContaining({ uid: 3 }) }),
      handoff: expect.objectContaining({
        html: "<p>ok</p>", identityId: "id-1", signatureId: "sig", signatureTouched: true, showCcBcc: true, savedKey: null,
        files: [{ path: "C:/f.txt", name: "f.txt", size: 4 }],
      }),
    });
  });

  it("a failure reports the error and reopens the message in a compose window with its content", async () => {
    send.mockRejectedValue(new Error("boom"));
    const pending = begin(input({ saved: draftRef(4) }));
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(pending.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(toasts.items.some((t) => t.kind === "error" && t.message.includes("Could not send the message") && t.message.includes("open again"))).toBe(true);
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ subject: "Re: Plan" }),
      handoff: expect.objectContaining({ html: "<p>ok</p>", saved: draftRef(4) }),
    });
  });

  it("with another inline composer open on the same message, an inline undo waits for it, then opens", async () => {
    const src = { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3 };
    mail.reader.openKey = JSON.stringify(["a", "INBOX", 1, 3]);
    mail.reader.openRef = src;
    mail.reader.detail = detailOf(src, { subject: "Plan" });
    mail.composer.openInline({ ...emptyDraft("a"), subject: "Other" });
    const pending = begin(input({ inline: true }));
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

  it("two sends in flight do not interfere", async () => {
    const one = begin(input());
    const two = begin(input());
    two.cancel();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    expect(send).toHaveBeenCalledTimes(1);
    expect(await one.result).toBe("sent");
    expect(await two.result).toBe("cancelled");
  });

  it("dispatches from the snapshot; a hanging save or read on the send path cannot delay it", async () => {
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

  it("Undo reopens the message from memory at once, awaiting no IMAP call", async () => {
    const imap = [
      vi.spyOn(api, "saveDraft").mockReturnValue(new Promise(() => {})),
      vi.spyOn(api, "getDraft").mockReturnValue(new Promise(() => {})),
      vi.spyOn(api, "deleteDraft").mockReturnValue(new Promise(() => {})),
    ];
    const pending = begin(input({ saved: draftRef(4) }));
    pending.cancel();
    await pending.result;
    await vi.advanceTimersByTimeAsync(0);
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ subject: "Re: Plan" }),
      handoff: expect.objectContaining({ saved: draftRef(4), html: "<p>ok</p>" }),
    });
    expect(imap.every((m) => m.mock.calls.length === 0)).toBe(true);
  });

  it("a failed send reopens with the uncertain-delivery warning; a plain Undo does not", async () => {
    send.mockRejectedValue(new Error("boom"));
    const failed = begin(input({ saved: draftRef(4) }));
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(failed.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(openWindowHandoff).toHaveBeenLastCalledWith(expect.objectContaining({
      handoff: expect.objectContaining({ uncertain: true, saved: draftRef(4) }),
    }));
    const undone = begin(input());
    undone.cancel();
    await undone.result;
    await vi.advanceTimersByTimeAsync(0);
    const lastHandoff = openWindowHandoff.mock.calls.at(-1)?.[0]?.handoff;
    expect(lastHandoff?.uncertain).toBeUndefined();
  });

  it("an uncertain failure with another inline composer open is queued with its warning", async () => {
    send.mockRejectedValue(new Error("boom"));
    const src = { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3 };
    mail.reader.openKey = JSON.stringify(["a", "INBOX", 1, 3]);
    mail.reader.openRef = src;
    mail.reader.detail = detailOf(src, { subject: "Plan" });
    mail.composer.openInline({ ...emptyDraft("a"), subject: "Other" });
    const pending = begin(input({ inline: true }));
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(pending.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(mail.composer.queue).toHaveLength(1);
    expect(mail.composer.queue[0].handoff.uncertain).toBe(true);
  });
});

describe("the send settles its save before it goes", () => {
  it("waits for the save in flight, then sends with the DraftRef that save returned", async () => {
    const latest = pendingSource();
    const pending = begin(input({ source: latest.promise }));
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).not.toHaveBeenCalled();
    latest.finish(source(draftRef(7)));
    await vi.advanceTimersByTimeAsync(0);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][4]).toEqual(draftRef(7));
    expect(send.mock.calls[0][2]).toMatchObject({ attachments: [{ path: "C:/f.txt" }], forward: null });
    expect(await pending.result).toBe("sent");
  });

  it("Undo while the save is still in flight reopens the message with the DraftRef that save returned", async () => {
    const latest = pendingSource();
    const pending = begin(input({ source: latest.promise }));
    pending.cancel();
    expect(await pending.result).toBe("cancelled");
    latest.finish(source(draftRef(7)));
    await vi.advanceTimersByTimeAsync(0);
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ subject: "Re: Plan" }),
      handoff: expect.objectContaining({ saved: draftRef(7), files }),
    });
    expect(send).not.toHaveBeenCalled();
  });

  it("the claim follows the draft the save replaced: a send of that draft is refused while this one is pending", async () => {
    const pending = begin(input({ source: Promise.resolve(source(draftRef(7))) }));
    await vi.advanceTimersByTimeAsync(0);
    expect(startPendingSend(input({ saved: draftRef(7) }))).toBeNull();
    pending.cancel();
    await pending.result;
  });

  it("a last save that could not read its attachments back is not sent: it reopens with the error, not as uncertain", async () => {
    const pending = begin(input({ source: Promise.resolve(source(draftRef(7), { stale: true })) }));
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).not.toHaveBeenCalled();
    await expect(pending.result).rejects.toThrow("Could not read the attachments back");
    await vi.advanceTimersByTimeAsync(0);
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ subject: "Re: Plan" }),
      handoff: expect.not.objectContaining({ uncertain: true }),
    });
    expect(toasts.items.some((t) => t.kind === "error" && t.message.includes("Could not send the message"))).toBe(true);
  });
});

describe("a draft whose send is pending", () => {
  it("cannot be opened again; the message is refused with a toast, and opens once the send is undone", async () => {
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-2");
    const pending = begin(input({ saved: draftRef(4) }));
    await mail.resumeDraft(draftRef(4));
    expect(openWindow).not.toHaveBeenCalled();
    expect(mail.composer.draft).toBeNull();
    expect(toasts.items.some((t) => t.message === "This message is being sent.")).toBe(true);
    pending.cancel();
    await pending.result;
    await vi.advanceTimersByTimeAsync(0);
    await mail.resumeDraft(draftRef(4));
    expect(openWindow).toHaveBeenCalledTimes(1);
  });

  it("is claimed synchronously, and released when the send succeeds or fails", async () => {
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-2");
    const ok = begin(input({ saved: draftRef(9) }));
    await mail.resumeDraft(draftRef(9));
    expect(openWindow).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await ok.result;
    await mail.resumeDraft(draftRef(9));
    expect(openWindow).toHaveBeenCalledTimes(1);
    send.mockRejectedValue(new Error("boom"));
    const bad = begin(input({ saved: draftRef(8) }));
    const failed = expect(bad.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await failed;
    await mail.resumeDraft(draftRef(8));
    expect(openWindow).toHaveBeenCalledTimes(2);
  });

  it("an unrelated draft opens as before", async () => {
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-2");
    begin(input({ saved: draftRef(4) })).cancel();
    const other = begin(input({ saved: draftRef(6) }));
    await mail.resumeDraft(draftRef(5));
    other.cancel();
    expect(openWindow).toHaveBeenCalledTimes(1);
  });

  it("Undo after an inline composer closed reopens inline while the reader still shows that message, and falls back to a compose window when the host is gone", async () => {
    const source = { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3 };
    // Reader is showing the replied-to message: Undo reopens inline.
    mail.reader.openKey = JSON.stringify(["a", "INBOX", 1, 3]);
    mail.reader.openRef = source;
    mail.reader.detail = detailOf(source, { subject: "Plan" });
    const inlineSend = begin(input({ inline: true }));
    inlineSend.cancel();
    await inlineSend.result;
    await vi.advanceTimersByTimeAsync(0);
    expect(mail.composer.draft).toMatchObject({ subject: "Re: Plan" });
    expect(mail.composer.inlineOpen).toBe(true);
    expect(takeHandoff()).toMatchObject({ html: "<p>ok</p>" });

    // Reader switched to a different message: Undo falls back to compose window.
    mail.composer.reset();
    const other = { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 99 };
    mail.reader.openKey = JSON.stringify(["a", "INBOX", 1, 99]);
    mail.reader.openRef = other;
    mail.reader.detail = detailOf(other, { subject: "Other" });
    const switchedSend = begin(input({ inline: true }));
    switchedSend.cancel();
    await switchedSend.result;
    await vi.advanceTimersByTimeAsync(0);
    expect(mail.composer.draft).toBeNull();
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ subject: "Re: Plan" }),
      handoff: expect.objectContaining({ html: "<p>ok</p>" }),
    });

    // Reader closed: Undo falls back to compose window.
    openWindowHandoff.mockClear();
    mail.closeReader();
    const closedSend = begin(input({ inline: true }));
    closedSend.cancel();
    await closedSend.result;
    await vi.advanceTimersByTimeAsync(0);
    expect(mail.composer.draft).toBeNull();
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ subject: "Re: Plan" }),
      handoff: expect.objectContaining({ html: "<p>ok</p>" }),
    });
  });

  it("holds isSendBusy, quit guard, and draft claim after Undo until an in-flight autosave settles and reopens", async () => {
    const saved = draftRef(7);
    let resolveSource!: (s: SendSource) => void;
    const pendingSource = new Promise<SendSource>((r) => { resolveSource = r; });
    const send = begin(input({ saved, source: pendingSource }));

    // Undo while the pre-existing autosave is still in flight.
    expect(send.cancel()).toBe(true);
    expect(await send.result).toBe("cancelled");
    await vi.advanceTimersByTimeAsync(0);

    // Pill is dismissed immediately, but quit and draft resume must stay blocked until reopen finishes.
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-2");
    expect(toasts.items.some((t) => t.pill)).toBe(false);
    expect(mail.composer.draft).toBeNull();
    expect(isSendBusy()).toBe(true);
    expect(beginClosing()).toBe(false);
    expect(isSendPending(saved)).toBe(true);
    await mail.resumeDraft(saved);
    expect(openWindow).not.toHaveBeenCalled();

    // Once the in-flight autosave settles, the composer reopens and both guards release.
    const nextSaved = draftRef(8);
    resolveSource(source(nextSaved));
    await vi.advanceTimersByTimeAsync(0);
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ subject: "Re: Plan" }),
      handoff: expect.objectContaining({ saved: nextSaved }),
    });
    expect(isSendBusy()).toBe(false);
    expect(isSendPending(saved)).toBe(false);
    expect(isSendPending(nextSaved)).toBe(false);
    expect(beginClosing()).toBe(true);
    endClosing();
  });

  it("holds isSendBusy and draft claim on a failed send with a pending source until reopen finishes", async () => {
    const saved = draftRef(11);
    let resolveSource!: (s: SendSource) => void;
    const pendingSource = new Promise<SendSource>((r) => { resolveSource = r; });
    send.mockRejectedValue(new Error("smtp down"));
    const pending = begin(input({ saved, source: pendingSource }));
    const failed = expect(pending.result).rejects.toThrow("smtp down");

    // Undo window elapses while source is still pending: send waits on source, guards remain held.
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    expect(isSendBusy()).toBe(true);
    expect(isSendPending(saved)).toBe(true);
    expect(beginClosing()).toBe(false);

    // Source settles -> send rejects -> reopen restores the message -> guards release.
    const nextSaved = draftRef(12);
    resolveSource(source(nextSaved));
    await failed;
    await vi.advanceTimersByTimeAsync(0);
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ subject: "Re: Plan" }),
      handoff: expect.objectContaining({ saved: nextSaved, uncertain: true }),
    });
    expect(isSendBusy()).toBe(false);
    expect(isSendPending(saved)).toBe(false);
    expect(isSendPending(nextSaved)).toBe(false);
    expect(beginClosing()).toBe(true);
    endClosing();
  });

  it("reopens intact with error and sends nothing when input.source rejects", async () => {
    const saved = draftRef(13);
    const rejecting = Promise.reject(new Error("autosave boom"));
    rejecting.catch(() => {});
    const pending = begin(input({ saved, files, source: rejecting }));
    const failed = expect(pending.result).rejects.toThrow();

    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await failed;
    await vi.advanceTimersByTimeAsync(0);

    expect(send).not.toHaveBeenCalled();
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ to: "x@y.z", subject: "Re: Plan" }),
      handoff: expect.objectContaining({ html: "<p>ok</p>", saved, files }),
    });
    const handoff = openWindowHandoff.mock.calls.at(-1)?.[0]?.handoff;
    expect(handoff?.uncertain).toBeUndefined();
    expect(toasts.items.some((t) => t.kind === "error" && t.message.startsWith("Could not send the message:"))).toBe(true);
    expect(isSendBusy()).toBe(false);
    expect(isSendPending(saved)).toBe(false);
    expect(beginClosing()).toBe(true);
    endClosing();
  });

  it("reopens intact on Undo even when input.source rejects", async () => {
    const saved = draftRef(14);
    let rejectSource!: (err: unknown) => void;
    const pendingSource = new Promise<SendSource>((_res, rej) => { rejectSource = rej; });
    const pending = begin(input({ saved, files, source: pendingSource }));

    expect(pending.cancel()).toBe(true);
    expect(await pending.result).toBe("cancelled");
    expect(isSendBusy()).toBe(true);
    expect(isSendPending(saved)).toBe(true);

    rejectSource(new Error("autosave boom"));
    await vi.advanceTimersByTimeAsync(0);

    expect(send).not.toHaveBeenCalled();
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ to: "x@y.z", subject: "Re: Plan" }),
      handoff: expect.objectContaining({ html: "<p>ok</p>", saved, files }),
    });
    const handoff = openWindowHandoff.mock.calls.at(-1)?.[0]?.handoff;
    expect(handoff?.uncertain).toBeUndefined();
    expect(isSendBusy()).toBe(false);
    expect(isSendPending(saved)).toBe(false);
    expect(beginClosing()).toBe(true);
    endClosing();
  });
});
