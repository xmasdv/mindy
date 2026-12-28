// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import {
  detectForgottenAttachment,
  extractNonQuotedText,
  FORGOTTEN_ATTACHMENT_KEY,
  loadForgottenAttachmentCheck,
  parseForgottenAttachmentCheck,
  saveForgottenAttachmentCheck,
  stripPlainTextQuotes,
} from "./forgotten-attachment";

describe("forgotten-attachment detection", () => {
  it("detects English attachment keywords when no attachments are present", () => {
    const positives = [
      "Please see attached the quarterly report.",
      "I've attached the invoice for March.",
      "I have attached the slides.",
      "Find attached the signed contract.",
      "Here is the attachment you asked for.",
      "Let me know if you can open the attachments.",
      "Attaching the draft now.",
    ];
    for (const text of positives) {
      expect(detectForgottenAttachment({ text, attachmentCount: 0 }), text).not.toBeNull();
    }
  });

  it("detects Spanish attachment keywords when no attachments are present", () => {
    const positives = [
      "Te adjunto el presupuesto actualizado.",
      "Les adjunto la factura de este mes.",
      "Va el archivo adjunto con los detalles.",
      "Adjunto el documento solicitado.",
      "Aquí está la planilla adjunta.",
      "Hemos adjuntado los comprobantes.",
      "Te adjunté el PDF ayer.",
    ];
    for (const text of positives) {
      expect(detectForgottenAttachment({ text, attachmentCount: 0 }), text).not.toBeNull();
    }
  });

  it("does not trigger on normal messages without attachment keywords", () => {
    expect(detectForgottenAttachment({ text: "Hi team, let's meet tomorrow at 10.", attachmentCount: 0 })).toBeNull();
    expect(detectForgottenAttachment({ text: "Hola equipo, nos vemos mañana a las 10.", attachmentCount: 0 })).toBeNull();
    expect(detectForgottenAttachment({ text: "The part is unattached from the frame.", attachmentCount: 0 })).toBeNull();
  });

  it("skips detection when an attachment is already present", () => {
    expect(detectForgottenAttachment({ text: "Please see attached.", attachmentCount: 1 })).toBeNull();
    expect(detectForgottenAttachment({ text: "Te adjunto el archivo.", attachmentCount: 2 })).toBeNull();
  });

  it("skips detection when disabled", () => {
    expect(detectForgottenAttachment({ text: "Please see attached.", attachmentCount: 0, enabled: false })).toBeNull();
  });

  it("ignores quoted reply HTML (data-mindy-quote, blockquote, gmail_quote, signatures)", () => {
    const htmlWithMindyQuote =
      '<p>Thanks, looks great!</p><div data-mindy-quote=""><p>On Mon, Alice wrote:</p><blockquote>Please see attached the PDF.</blockquote></div>';
    expect(detectForgottenAttachment({ html: htmlWithMindyQuote, attachmentCount: 0 })).toBeNull();

    const htmlWithBlockquote =
      "<p>Recibido, gracias.</p><blockquote>Te adjunto el contrato firmado.</blockquote>";
    expect(detectForgottenAttachment({ html: htmlWithBlockquote, attachmentCount: 0 })).toBeNull();

    const htmlWithSignature =
      '<p>See you Friday.</p><div data-mindy-signature="sig-1"><p>Confidentiality notice: this email and any attachments are confidential.</p></div>';
    expect(detectForgottenAttachment({ html: htmlWithSignature, attachmentCount: 0 })).toBeNull();
  });

  it("still detects keywords in the new reply text above a quoted original", () => {
    const html =
      '<p>I have attached the revised version.</p><div data-mindy-quote=""><p>Thanks!</p></div>';
    expect(detectForgottenAttachment({ html, attachmentCount: 0 })).not.toBeNull();
  });

  it("ignores plain-text quoted lines and English/Spanish attribution blocks", () => {
    const chevronReply = "Sounds good, thanks!\n\n> Please see attached the report.\n> Let me know.";
    expect(detectForgottenAttachment({ text: chevronReply, attachmentCount: 0 })).toBeNull();

    const enAttribution = "Got it, thank you.\n\nOn Mon, Dec 28, 2026 at 10:00 AM Alice wrote:\nPlease see attached.";
    expect(detectForgottenAttachment({ text: enAttribution, attachmentCount: 0 })).toBeNull();

    const esAttribution = "Perfecto, gracias.\n\nEl lun, 28 dic 2026 a las 10:00, Alicia escribió:\nTe adjunto el archivo.";
    expect(detectForgottenAttachment({ text: esAttribution, attachmentCount: 0 })).toBeNull();

    const forwarded = "FYI below.\n\n---------- Forwarded message ---------\nPlease find attached the invoice.";
    expect(detectForgottenAttachment({ text: forwarded, attachmentCount: 0 })).toBeNull();
  });

  it("strips plain-text quotes cleanly", () => {
    expect(stripPlainTextQuotes("Hello\n> quoted line\nWorld")).toBe("Hello\nWorld");
    expect(extractNonQuotedText({ html: "<p>Top</p><blockquote>Bottom</blockquote>" })).toBe("Top");
  });
});

describe("forgotten-attachment preference persistence", () => {
  it("defaults to enabled and persists false/true values", () => {
    expect(parseForgottenAttachmentCheck(null)).toBe(true);
    expect(parseForgottenAttachmentCheck(undefined)).toBe(true);
    expect(parseForgottenAttachmentCheck("true")).toBe(true);
    expect(parseForgottenAttachmentCheck("false")).toBe(false);

    const backing = new Map<string, string>();
    const storage = {
      getItem: (k: string) => backing.get(k) ?? null,
      setItem: (k: string, v: string) => {
        backing.set(k, v);
      },
    };
    expect(loadForgottenAttachmentCheck(storage)).toBe(true);
    saveForgottenAttachmentCheck(false, storage);
    expect(backing.get(FORGOTTEN_ATTACHMENT_KEY)).toBe("false");
    expect(loadForgottenAttachmentCheck(storage)).toBe(false);
    saveForgottenAttachmentCheck(true, storage);
    expect(loadForgottenAttachmentCheck(storage)).toBe(true);
  });
});
