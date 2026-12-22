import type { MessageDetail, MessageRef } from "./types";
import { t } from "#lib/i18n";
import { api } from "#lib/api";
import { userMessage } from "#lib/errors";
import { toasts } from "#lib/toast.svelte";

type FetchPrintMessage = (ref: MessageRef) => Promise<MessageDetail>;

function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

/** A fresh, privacy-restricted view: never reuse a reader that may show remote images. */
export async function printMessage(ref: MessageRef, fetch: FetchPrintMessage, print: (html: string) => void): Promise<void> {
  const message = await fetch(ref);
  const from = message.from.map((a) => a.name ? `${a.name} <${a.email}>` : a.email).join(", ");
  const body = message.html.trim() || `<pre>${escapeHtml(message.text)}</pre>`;
  print(`<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'"><style>body{font:14px sans-serif;color:#111} pre{white-space:pre-wrap;overflow-wrap:anywhere} img{max-width:100%}</style></head><body><h1>${escapeHtml(message.subject || t("message.noSubject"))}</h1><p>${escapeHtml(from)}</p>${body}</body></html>`);
}

/** Prints a message the way the reader's Print button does. A request while one is already running is ignored. */
let printing = false;
export async function printMessageNow(ref: MessageRef): Promise<void> {
  if (printing) return;
  printing = true;
  try {
    await printMessage(ref, api.getPrintMessage, printDocument);
  } catch (e) {
    toasts.error(t("reader.printFailed", { reason: userMessage(e) }));
  } finally {
    printing = false;
  }
}

/** Saves a message as .eml through the save dialog; a cancelled dialog saves nothing and shows no toast. */
export async function exportMessageNow(ref: MessageRef): Promise<void> {
  try {
    const path = await api.exportMessage(ref);
    if (path) toasts.success(t("mail.reader.attachmentSaved", { path }));
  } catch (e) {
    toasts.error(t("reader.exportFailed", { reason: userMessage(e) }));
  }
}

/** Print the isolated message frame, not the application window. */
export function printDocument(html: string): void {
  const frame = document.createElement("iframe");
  frame.setAttribute("sandbox", "allow-same-origin allow-modals");
  frame.style.cssText = "position:fixed;width:1px;height:1px;left:-10000px;top:0;border:0";
  frame.onload = () => {
    const target = frame.contentWindow;
    if (!target) { frame.remove(); return; }
    target.addEventListener("afterprint", () => frame.remove(), { once: true });
    target.focus();
    target.print();
  };
  frame.srcdoc = html;
  document.body.appendChild(frame);
}
