import type { MessageDetail } from "./types";
import { tr } from "#lib/locale.svelte";

export type MessageLocation = { accountId: string; folder: string; uid: number };
type FetchPrintMessage = (accountId: string, folder: string, uid: number) => Promise<MessageDetail>;

function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

/** A fresh, privacy-restricted view: never reuse a reader that may show remote images. */
export async function printMessage(location: MessageLocation, fetch: FetchPrintMessage, print: (html: string) => void): Promise<void> {
  const message = await fetch(location.accountId, location.folder, location.uid);
  const from = message.from.map((a) => a.name ? `${a.name} <${a.email}>` : a.email).join(", ");
  const body = message.html.trim() || `<pre>${escapeHtml(message.text)}</pre>`;
  print(`<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'"><style>body{font:14px sans-serif;color:#111} pre{white-space:pre-wrap;overflow-wrap:anywhere} img{max-width:100%}</style></head><body><h1>${escapeHtml(message.subject || tr("(no subject)", "(sin asunto)"))}</h1><p>${escapeHtml(from)}</p>${body}</body></html>`);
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
