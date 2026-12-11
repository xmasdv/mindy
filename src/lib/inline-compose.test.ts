import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { emptyDraft } from "./format";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { putHandoff, takeHandoff, type ComposeHandoff } from "./compose-handoff";
import { parseSender, senderOptions, senderValue, showSender } from "./compose-sender";
import { showUndoSendToast } from "./compose-undo";
import { UNDO_SEND_SECONDS } from "./undo-send";
import type { Account, Identity, MessageDetail } from "./types";
import { live, resetStore } from "./test-support";
import { rowKey } from "./mail/rows";
import composer from "./components/Composer.svelte?raw";
import inlineComposer from "./components/InlineComposer.svelte?raw";
import reader from "./components/Reader.svelte?raw";
import chips from "./components/RecipientChips.svelte?raw";
import editorSrc from "./components/RichTextEditor.svelte?raw";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;
const detail = {
  ref: { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3 }, uid: 3, folder: "INBOX", subject: "Plan", from: [{ name: "Alan", email: "alan@example.org" }], to: [], cc: [], replyTo: [],
  date: null, messageId: "<m@x>", references: [], html: "<p>Hi</p>", text: "Hi", attachments: [], remoteImages: "none",
} as unknown as MessageDetail;

function openMessage() {
  mail.accounts = [account];
  mail.current = { accountId: "a", folder: "INBOX" };
  mail.messages = [live("a", "INBOX", 3, 1, { seen: true, subject: "Plan" }), live("a", "INBOX", 9, 1, { seen: true })];
  mail.openKey = rowKey(mail.messages[0]);
  mail.openRef = mail.messages[0].ref!;
  mail.detail = detail;
}

beforeEach(() => {
  resetStore(mail);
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
    await mail.open(rowKey(mail.messages[0]));
    expect(closer).not.toHaveBeenCalled();
    await mail.open(rowKey(mail.messages[1]));
    expect(closer).toHaveBeenCalledTimes(1);
    expect(mail.openKey).toBe(rowKey(mail.messages[0]));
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
    expect(inlineComposer).toContain("<Composer draft={mail.compose} inline {cmdTarget} />");
    expect(reader).toMatch(/<InlineComposer cmdTarget=\{cmdSlot\} \/>[\s\S]*class="body"/);
    expect(reader.indexOf("<InlineComposer")).toBeGreaterThan(reader.indexOf('class="meta"'));
  });

  it("the command bar replaces the reader toolbar while replying", () => {
    expect(reader).toContain("const composing = $derived(!!detail && !!mail.compose && mail.composeInline)");
    expect(reader).toMatch(/\{#if composing\}\s*<div class="toolbar cmd-slot" bind:this=\{cmdSlot\}/);
    expect(reader).toContain('<div class="toolbar" hidden={composing}');
    const bar = composer.slice(composer.indexOf('class="cmdbar"'), composer.indexOf('<form class="panel"'));
    for (const label of ['"Send", "Enviar"', '"Attach", "Adjuntar"', '"Signature", "Firma"', '"Format", "Formato"', '"Discard", "Descartar"', '"Draft saved", "Borrador guardado"']) {
      expect(bar).toContain(label);
    }
    expect(bar).toContain("showFormat = !showFormat");
    expect(composer).toContain('tr("Open in window", "Abrir en ventana")');
    expect(composer).toContain("mail.popOutCompose");
    expect(composer).toContain('inline && event.key === "Escape"');
  });

  it("hides the original's own header and body while replying, since it is shown under the reply", () => {
    expect(reader).toMatch(/\{#if !composing\}\s*<h2 class="subject">/);
    expect(reader).toMatch(/\{#if !composing\}\s*\{#if detail.attachments.length\}/);
  });

  it("the inline composer is flush: no card, no border, no shadow, no inner scroll", () => {
    const css = composer.slice(composer.indexOf("<style>"));
    const rule = css.match(/\n\s*\.inline-composer \{[^}]*\}/)![0];
    expect(rule).not.toMatch(/border|shadow|overflow|background/);
    expect(css).not.toContain(".inline-composer .editor-wrap");
    const inlineForm = composer.slice(composer.indexOf("{#snippet inlineForm()}"), composer.indexOf("{#if active}"));
    expect(inlineForm).toContain("<RichTextEditor flush hideQuote");
    expect(inlineForm).not.toContain("<header");
    expect(inlineForm).not.toContain("<footer");
    expect(inlineForm).not.toContain('aria-label={tr("Close", "Cerrar")}');
    expect(editorSrc).toMatch(/\.flush \.surface \{\s*overflow: visible;/);
  });

  it("subject is a heading-styled input and recipients are one chip row per field", () => {
    expect(composer).toMatch(/<input class="subject-line" bind:value=\{draft.subject\}/);
    expect(composer).toContain('<RecipientChips label={tr("To", "Para")}');
    expect(composer).toContain('<RecipientChips label="Cc"');
    expect(composer).toContain("{#if showCc}");
    expect(chips).toContain("<RecipientInput");
    expect(chips).toContain('aria-label={`${tr("Remove", "Quitar")} ${p.name}`}');
  });

  it("collapses the original to three lines and expands it with Mostrar todo", () => {
    expect(composer).toContain('Mensaje original de ${original.sender}');
    expect(composer).toContain("-webkit-line-clamp: 3");
    expect(composer).toContain('tr("Show all", "Mostrar todo")');
    expect(composer).toMatch(/\{#if showOriginal\}[\s\S]*<MessageFrame html=\{original.html\}[\s\S]*\{:else\}\s*<div class="clamp">/);
  });

  it("offers Abrir en ventana inline only, and Esc closes it", () => {
    expect(composer).toContain('tr("Open in window", "Abrir en ventana")');
    expect(composer).toContain('inline && event.key === "Escape"');
    expect(composer).toContain("mail.popOutCompose");
  });

  it("has no separate Identity row; the modal keeps Send and Discard in its footer", () => {
    expect(composer).not.toContain('"Identidad"');
    const footer = composer.slice(composer.indexOf("<footer>"), composer.indexOf("</footer>"));
    expect(footer).toContain('"Enviar"');
    expect(footer).toContain('"Descartar"');
    expect(footer).not.toContain('"Adjuntar"');
    expect(composer).toMatch(/<RichTextEditor content[\s\S]*snippet extra\(\)[\s\S]*"Adjuntar"/);
  });

  it("the From line only shows when there is a choice", () => {
    expect(composer).toMatch(/\{#if senderShown\}\s*<div class="rl from">/);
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
