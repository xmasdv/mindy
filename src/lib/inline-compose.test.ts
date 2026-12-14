import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { putHandoff, takeHandoff, type ComposeHandoff } from "./compose-handoff";
import { parseSender, senderOptions, senderValue, showSender } from "./compose-sender";
import { showUndoSendToast } from "./compose-undo";
import { UNDO_SEND_SECONDS } from "./undo-send";
import type { Account, Identity, MessageDetail } from "./types";
import { live, refOfRow, resetStore, rowKey } from "./test-support";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;
const detail = {
  accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3, subject: "Plan", from: [{ name: "Alan", email: "alan@example.org" }], to: [], cc: [], replyTo: [],
  date: null, messageId: "<m@x>", references: [], html: "<p>Hi</p>", text: "Hi", attachments: [], remoteImages: "none",
} as unknown as MessageDetail;

function openMessage() {
  mail.accounts.items = [account];
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.list.messages = [live("a", "INBOX", 3, 1, { seen: true, subject: "Plan" }), live("a", "INBOX", 9, 1, { seen: true })];
  mail.reader.openKey = rowKey(mail.list.messages[0]);
  mail.reader.openRef = refOfRow(mail.list.messages[0]);
  mail.reader.detail = detail;
}

beforeEach(() => {
  resetStore(mail);
  mail.closeCompose();
  mail.composer.setInlineCloser(null);
  openMessage();
});

describe("inline reply", () => {
  it.each(["reply", "replyAll", "forward"] as const)("%s opens inline in the reader", (mode) => {
    mail.startCompose(mode);
    expect(mail.composer.draft?.mode).toBe(mode);
    expect(mail.composer.inlineOpen).toBe(true);
  });

  it("a new message opens a compose window", () => {
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-1");
    mail.startCompose("new");
    expect(openWindow).toHaveBeenCalledWith("a");
    expect(mail.composer.draft).toBeNull();
  });

  it("opening in a window hands the draft and state to openComposeWindow", async () => {
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-1");
    mail.startCompose("reply");
    const draft = { ...mail.composer.draft!, subject: "Re: Plan (edited)" };
    const handoff: ComposeHandoff = {
      html: "<p>typed</p>", identityId: null, signatureId: "", signatureTouched: false, files: [], forwarded: [],
      saved: null, savedKey: null, showCcBcc: false, imagesBlocked: false,
    };
    const promise = mail.popOutCompose(draft, handoff);
    await vi.waitFor(() => expect(openWindow).toHaveBeenCalledOnce());
    expect(openWindow.mock.calls[0][0]).toBe("a");
    expect(openWindow.mock.calls[0][1]?.handoffId).toBeTruthy();
    void promise.catch(() => {});
  });

  it("closing clears the inline composer and a following new message opens a compose window", () => {
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-1");
    mail.startCompose("reply");
    mail.closeCompose();
    expect(mail.composer.draft).toBeNull();
    expect(mail.composer.inlineOpen).toBe(false);
    mail.startCompose("new");
    expect(openWindow).toHaveBeenCalledWith("a");
  });

  it("does not start a second inline composer while one is open", () => {
    mail.startCompose("reply");
    const first = mail.composer.draft;
    mail.startCompose("forward");
    expect(mail.composer.draft).toBe(first);
  });

  it("opening the same message keeps the inline reply; another one asks it to close first", async () => {
    mail.startCompose("reply");
    const closer = vi.fn(async () => false);
    mail.composer.setInlineCloser(closer);
    await mail.open(rowKey(mail.list.messages[0]));
    expect(closer).not.toHaveBeenCalled();
    await mail.open(rowKey(mail.list.messages[1]));
    expect(closer).toHaveBeenCalledTimes(1);
    expect(mail.reader.openKey).toBe(rowKey(mail.list.messages[0]));
    expect(mail.composer.draft).not.toBeNull();
  });

  it("a resumed draft opens in a compose window even when an inline reply is open", async () => {
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-2");
    mail.startCompose("reply");
    await mail.resumeDraft({ accountId: "a", folder: "Drafts", uid: 7, uidValidity: 1 });
    expect(openWindow).toHaveBeenCalledWith("a", { draftFolder: "Drafts", draftUid: 7, draftUidValidity: 1 });
    expect(mail.composer.inlineOpen).toBe(true);
  });
});

describe("pop-out handoff", () => {
  const handoff: ComposeHandoff = {
    html: "<p>typed</p>", identityId: null, signatureId: "", signatureTouched: false, files: [], forwarded: [],
    saved: null, savedKey: null, showCcBcc: false, imagesBlocked: false,
  };

  it("is handed to the next modal composer once", () => {
    putHandoff(handoff);
    expect(takeHandoff()).toBe(handoff);
    expect(takeHandoff()).toBeNull();
  });
});

// The rendered inline reply (reader hosting, command bar, original, From line, chips) is tested in components/Composer.test.ts.

describe("sender list", () => {
  const second = { id: "b", email: "bo@example.com", displayName: "" } as Account;
  const alias: Identity = { id: "i1", displayName: "Work", email: "ada@work.test", replyTo: null };

  it("is hidden with one account and no extra identity, shown otherwise", () => {
    expect(showSender([account], [])).toBe(false);
    expect(showSender([account], [alias])).toBe(true);
    expect(showSender([account, second], [])).toBe(true);
  });

  it("folds identities into the account's entry; other accounts only when composing new", () => {
    const values = (o: { value: string }[]) => o.map((x) => parseSender(x.value));
    expect(values(senderOptions([account, second], "a", [alias], true))).toEqual([
      { accountId: "a", identityId: "" }, { accountId: "a", identityId: "i1" }, { accountId: "b", identityId: "" },
    ]);
    expect(values(senderOptions([account, second], "a", [alias], false))).toEqual([
      { accountId: "a", identityId: "" }, { accountId: "a", identityId: "i1" },
    ]);
    expect(senderOptions([account], "a", [alias], false)[1].label).toBe("Work <ada@work.test>");
    expect(parseSender(senderValue("a", "i1"))).toEqual({ accountId: "a", identityId: "i1" });
  });
});

describe("undo-send toast", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    toasts.items.splice(0).forEach((t) => toasts.dismiss(t.id));
    vi.useRealTimers();
  });

  it("shows 'Sending…' with Undo for the whole window, then leaves: no countdown, no close button", () => {
    const cancel = vi.fn();
    showUndoSendToast(cancel);
    expect(UNDO_SEND_SECONDS).toBe(5);
    expect(toasts.items[0].message).toBe("Sending…");
    expect(toasts.items[0].action?.label).toBe("Undo");
    vi.advanceTimersByTime(UNDO_SEND_SECONDS * 1000 - 1);
    expect(toasts.items).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(toasts.items).toHaveLength(0);
    expect(cancel).not.toHaveBeenCalled();
  });

  it("Undo cancels the send and removes the toast", () => {
    const cancel = vi.fn();
    showUndoSendToast(cancel);
    vi.advanceTimersByTime(1000);
    toasts.items[0].action!.run();
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(toasts.items).toHaveLength(0);
    vi.advanceTimersByTime(10000);
    expect(toasts.items).toHaveLength(0);
  });

  it("an ordinary toast still disappears after its timeout", () => {
    toasts.info("hello");
    expect(toasts.items).toHaveLength(1);
    vi.advanceTimersByTime(3500);
    expect(toasts.items).toHaveLength(0);
  });
});
