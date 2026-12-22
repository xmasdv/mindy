// Native OS open routing for `mailto:` links and local `.eml` files:
// - Converts parsed RFC 6068 `MailtoDraft` payloads into a pre-filled ComposeDraft (never auto-sends)
// - Routes cold-start (`take_pending_os_opens`) and live (`shell:os-open`) events in the main window
import { listen } from "@tauri-apps/api/event";
import { api, isTauri } from "./api";
import { userMessage } from "./errors";
import { emptyDraft, escapeHtml, type ComposeDraft } from "./format";
import { toasts } from "./toast.svelte";
import type { MailtoDraft, OsOpenEvent } from "./types";

export const OS_OPEN_EVENT = "shell:os-open";

/** Turns plain text (from a `mailto:` body) into safe TipTap paragraph HTML. */
export function plainTextToHtml(body: string): string {
  if (!body) return "";
  return body
    .split("\n")
    .map((line) => (line ? `<p>${escapeHtml(line)}</p>` : "<p></p>"))
    .join("");
}

/** Builds a new ComposeDraft pre-filled from a parsed `mailto:` link. */
export function mailtoDraft(accountId: string, mailto: MailtoDraft): ComposeDraft {
  return {
    ...emptyDraft(accountId),
    to: mailto.to.join(", "),
    cc: mailto.cc.join(", "),
    bcc: mailto.bcc.join(", "),
    subject: mailto.subject,
    ...(mailto.body ? { initialBody: mailto.body } : {}),
  };
}

export interface OsOpenHandlers {
  ensureAccounts: () => Promise<void>;
  composeMailto: (draft: MailtoDraft) => void;
  openLocalEml: (localId: string) => Promise<string>;
  onError?: (error: unknown) => void;
}

export interface OsOpenTransport {
  takePending: () => Promise<OsOpenEvent[]>;
  subscribe: (handler: (event: OsOpenEvent) => void) => Promise<() => void>;
}

function defaultOsOpenTransport(): OsOpenTransport {
  return {
    takePending: () => (isTauri ? api.takePendingOsOpens() : Promise.resolve([])),
    subscribe: async (handler) => {
      if (!isTauri) return () => {};
      return listen<OsOpenEvent>(OS_OPEN_EVENT, (e) => handler(e.payload));
    },
  };
}

/** Dispatches a single OS open event (`mailto:` or local `.eml`) calmly. */
export async function handleOsOpenEvent(event: OsOpenEvent, handlers: OsOpenHandlers): Promise<void> {
  const report = handlers.onError ?? ((e: unknown) => toasts.error(userMessage(e)));
  if (event.kind === "eml") {
    try {
      await handlers.openLocalEml(event.localId);
    } catch (e) {
      report(e);
    }
    return;
  }
  try {
    await handlers.ensureAccounts();
    handlers.composeMailto({
      to: event.to,
      cc: event.cc,
      bcc: event.bcc,
      subject: event.subject,
      body: event.body,
    });
  } catch (e) {
    report(e);
  }
}

/**
 * Subscribes to live `shell:os-open` events first, then drains any cold-start
 * opens captured by Rust before the main window mounted. Returns cleanup.
 */
export async function connectOsOpen(
  handlers: OsOpenHandlers,
  transport: OsOpenTransport = defaultOsOpenTransport(),
): Promise<() => void> {
  let alive = true;
  const off = await transport.subscribe((event) => {
    if (!alive) return;
    void handleOsOpenEvent(event, handlers);
  });
  try {
    const pending = await transport.takePending();
    for (const event of pending) {
      if (!alive) break;
      await handleOsOpenEvent(event, handlers);
    }
  } catch (e) {
    (handlers.onError ?? ((err: unknown) => toasts.error(userMessage(err))))(e);
  }
  return () => {
    alive = false;
    off();
  };
}
