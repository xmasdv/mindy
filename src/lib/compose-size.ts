// The size meter of the composers. The limit is checked on the files' own sizes (compose-controller and
// compose.rs), so the meter counts the same bytes; the encoded size is what the mail servers will see.

/** Above this share of the limit the meter turns into a warning. */
export const SIZE_WARN_RATIO = 0.8;
/** Inline images alone (a signature logo) show no meter below this. */
const QUIET_BYTES = 1024 * 1024;

export type SizeLevel = "hidden" | "ok" | "near" | "over";

export function sizeLevel(bytes: number, limit: number, fileCount: number): SizeLevel {
  if (bytes > limit) return "over";
  if (bytes >= limit * SIZE_WARN_RATIO) return "near";
  return fileCount > 0 || bytes >= QUIET_BYTES ? "ok" : "hidden";
}

/** Bytes of base64 text for `bytes` of data, with its line breaks (76 characters + CRLF). */
export function base64Size(bytes: number): number {
  const chars = Math.ceil(bytes / 3) * 4;
  return chars + Math.ceil(chars / 76) * 2;
}

/** Approximate size of the message once encoded: attachments and inline images in base64, plus the body. */
export function encodedSize(attachmentBytes: number, html: string): number {
  const body = html.replace(/data:image\/[^"']*/gi, "");
  return base64Size(attachmentBytes) + new TextEncoder().encode(body).length;
}
