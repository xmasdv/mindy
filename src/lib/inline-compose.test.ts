import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { emptyDraft } from "./format";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { putHandoff, takeHandoff, type ComposeHandoff } from "./compose-handoff";
import { parseSender, senderOptions, senderValue, showSender } from "./compose-sender";
import { showUndoSendToast } from "./compose-undo";
import { UNDO_SEND_SECONDS } from "./undo-send";
import type { Account, Identity, MessageDetail } from "./types";
import composer from "./components/Composer.svelte?raw";
import inlineComposer from "./components/InlineComposer.svelte?raw";
import reader from "./components/Reader.svelte?raw";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;
const detail = {
  uid: 3, folder: "INBOX", subject: "Plan", from: [{ name: "Alan", email: "alan@example.org" }], to: [], cc: [], replyTo: [],
  date: null, messageId: "<m@x>", references: [], html: "<p>Hi</p>", text: "Hi", attachments: [], remoteImages: "none",
} as unknown as MessageDetail;

function openMessage() {
  mail.accounts = [account];
  mail.current = { accountId: "a", folder: "INBOX" };
  mail.messages = [{ uid: 3, seen: true, flagged: false, subject: "Plan", from: [], to: [], date: null, size: 0 } as never];
  mail.openUid = 3;
  mail.detail = detail;
}

beforeEach(() => {
  mail.closeCompose();
  mail.inlineCloser = null;
  openMessage();
});

describe("inline reply", () => {
  it.each(["reply", "replyAll", "forward"] as const)("%s opens in the reader, not in the modal", (mode) => {
    mail.startCompose(mode);
    expect(mail.compose?.mode).toBe(mode);
    expect(mail.composeInline).toBe(true);
  });

  it("a new message keeps the modal", () => {
    mail.startCompose("new");
    expect(mail.compose?.mode).toBe("new");
    expect(mail.composeInline).toBe(false);
  });

  it("opening in a window switches to the modal with the same draft", () => {
    mail.startCompose("reply");
    const draft = { ...mail.compose!, subject: "Re: Plan (edited)" };
    mail.popOutCompose(draft);
    expect(mail.composeInline).toBe(false);
    expect(mail.compose?.subject).toBe("Re: Plan (edited)");
    expect(mail.compose?.inReplyTo).toBe("<m@x>");
  });

  it("closing clears the composer and a following new message is modal again", () => {
    mail.startCompose("reply");
    mail.closeCompose();
    expect(mail.compose).toBeNull();
    expect(mail.composeInline).toBe(false);
    mail.startCompose("new");
    expect(mail.composeInline).toBe(false);
  });

  it("does not start a second composer while one is open", () => {
    mail.startCompose("reply");
    const first = mail.compose;
    mail.startCompose("forward");
    expect(mail.compose).toBe(first);
  });

  it("opening the same message keeps the inline reply; another one asks it to close first", async () => {
    mail.startCompose("reply");
    const closer = vi.fn(async () => false);
    mail.inlineCloser = closer;
    await mail.open(3);
    expect(closer).not.toHaveBeenCalled();
    await mail.open(9);
    expect(closer).toHaveBeenCalledTimes(1);
    expect(mail.openUid).toBe(3);
    expect(mail.compose).not.toBeNull();
  });

  it("a resumed draft opens in the modal", () => {
    mail.startCompose("reply");
    mail.popOutCompose(emptyDraft("a"));
    expect(mail.composeInline).toBe(false);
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

describe("markup", () => {
  it("the reader hosts the inline composer between the header and the body", () => {
    expect(inlineComposer).toContain("<Composer draft={mail.compose} inline />");
    expect(reader).toMatch(/<InlineComposer \/>[\s\S]*class="body"/);
    expect(reader.indexOf("<InlineComposer />")).toBeGreaterThan(reader.indexOf('class="meta"'));
  });

  it("offers Abrir en ventana inline only, and Esc closes it", () => {
    expect(composer).toContain('tr("Open in window", "Abrir en ventana")');
    expect(composer).toContain('inline && event.key === "Escape"');
    expect(composer).toContain("mail.popOutCompose");
  });

  it("has no separate Identity row and keeps Send and Discard in the footer", () => {
    expect(composer).not.toContain('"Identidad"');
    const footer = composer.slice(composer.indexOf("<footer>"), composer.indexOf("</footer>"));
    expect(footer).toContain('"Enviar"');
    expect(footer).toContain('"Descartar"');
    expect(footer).not.toContain('"Adjuntar"');
    expect(composer).toMatch(/<RichTextEditor[\s\S]*snippet extra\(\)[\s\S]*"Adjuntar"/);
  });

  it("attachment chips have a visible Abrir button besides double-click", () => {
    expect(reader).toContain('tr("Open", "Abrir")');
    expect(reader).toContain("ondblclick");
  });
});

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

  it("counts down from 5 and expires", () => {
    const cancel = vi.fn();
    showUndoSendToast(cancel);
    expect(UNDO_SEND_SECONDS).toBe(5);
    expect(toasts.items[0].message).toBe("Sending in 5 s");
    expect(toasts.items[0].action?.label).toBe("Undo");
    vi.advanceTimersByTime(2000);
    expect(toasts.items[0].message).toBe("Sending in 3 s");
    vi.advanceTimersByTime(3000);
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
