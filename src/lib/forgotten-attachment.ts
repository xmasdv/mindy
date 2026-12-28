// Local forgotten-attachment detector (#291).
// Runs purely in memory on the active draft before sending; zero network calls, zero telemetry.

export const FORGOTTEN_ATTACHMENT_KEY = "mindy.ui.forgottenAttachment";

type ReadableStorage = Pick<Storage, "getItem">;
type WritableStorage = Pick<Storage, "setItem">;

/** Defaults to enabled (`true`); only an explicit saved `"false"` turns it off. */
export function parseForgottenAttachmentCheck(value: unknown): boolean {
  return value !== "false";
}

export function loadForgottenAttachmentCheck(
  storage: ReadableStorage | null | undefined = typeof localStorage !== "undefined" ? localStorage : null,
): boolean {
  try {
    return parseForgottenAttachmentCheck(storage?.getItem(FORGOTTEN_ATTACHMENT_KEY));
  } catch {
    return true;
  }
}

export function saveForgottenAttachmentCheck(
  enabled: boolean,
  storage: WritableStorage | null | undefined = typeof localStorage !== "undefined" ? localStorage : null,
): void {
  try {
    storage?.setItem(FORGOTTEN_ATTACHMENT_KEY, enabled ? "true" : "false");
  } catch {
    /* storage unavailable */
  }
}

const QUOTE_SELECTORS = "[data-mindy-quote], blockquote, [data-mindy-signature], .gmail_quote, .yahoo_quoted";

const ATTRIBUTION_LINE_RE =
  /^\s*(?:On\s+.+\s+wrote:|El\s+.+\s+escribi[oó]:|-{2,}\s*(?:Original Message|Forwarded message|Mensaje original|Mensaje reenviado)\s*-{2,})\s*$/i;

const ATTRIBUTION_START_RE = /^\s*(?:On\s+.+|El\s+.+)\s*$/i;
const ATTRIBUTION_END_RE = /^\s*.+\s+(?:wrote:|escribi[oó]:)\s*$/i;

/** Removes plain-text quoted lines (`> ...`) and reply/forward attribution blocks. */
export function stripPlainTextQuotes(text: string): string {
  const lines = text.split(/\r?\n/);
  const kept: string[] = [];

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (ATTRIBUTION_LINE_RE.test(line)) break;
    // Handle a 2-line wrapped attribution header ("On Mon, ... \n Alice wrote:").
    if (
      i + 1 < lines.length &&
      ATTRIBUTION_START_RE.test(line) &&
      ATTRIBUTION_END_RE.test(lines[i + 1]) &&
      !line.trimStart().startsWith(">")
    ) {
      break;
    }
    if (line.trimStart().startsWith(">")) continue;
    kept.push(line);
  }

  return kept.join("\n").trim();
}

/** Extracts only the author's newly written text, excluding quoted replies, blockquotes, and signatures. */
export function extractNonQuotedText(input: { html?: string; text?: string }): string {
  const html = input.html?.trim() ?? "";
  if (html && typeof DOMParser !== "undefined") {
    const doc = new DOMParser().parseFromString(html, "text/html");
    doc.querySelectorAll(QUOTE_SELECTORS).forEach((el) => el.remove());
    doc.querySelectorAll("br").forEach((br) => br.replaceWith("\n"));
    doc.querySelectorAll("p, div, li, tr, h1, h2, h3, h4, h5, h6").forEach((el) => {
      el.insertAdjacentText("afterend", "\n");
    });
    return stripPlainTextQuotes(doc.body.textContent ?? "");
  }
  return stripPlainTextQuotes(input.text ?? "");
}

// High-signal English and Spanish attachment phrases/keywords (Unicode word-bounded, case-insensitive).
const ATTACHMENT_PATTERNS: readonly RegExp[] = [
  // English phrases and keywords
  /(?<![\p{L}\p{N}_])(?:please\s+find\s+attached|see\s+attached|find\s+attached|i(?:'ve|’ve|\s+have)\s+attached|attachments?|attached|attaching)(?![\p{L}\p{N}_])/iu,
  // Spanish phrases and keywords
  /(?<![\p{L}\p{N}_])(?:archivos?\s+adjuntos?|documentos?\s+adjuntos?|(?:te|le|les|os)\s+adjunto|en\s+el\s+adjunto|ver\s+adjunto|adjunt(?:o|a|os|as|ado|ada|ados|adas|ando|ar|amos|é|e))(?![\p{L}\p{N}_])/iu,
];

export interface ForgottenAttachmentInput {
  html?: string;
  text?: string;
  attachmentCount: number;
  enabled?: boolean;
}

/**
 * Returns the matched keyword/phrase when the non-quoted message body mentions an attachment
 * and `attachmentCount` is 0; otherwise returns `null`.
 */
export function detectForgottenAttachment(input: ForgottenAttachmentInput): string | null {
  if (input.enabled === false) return null;
  if (input.attachmentCount > 0) return null;

  const body = extractNonQuotedText(input);
  if (!body) return null;

  for (const pattern of ATTACHMENT_PATTERNS) {
    const match = pattern.exec(body);
    if (match?.[0]) return match[0];
  }
  return null;
}
