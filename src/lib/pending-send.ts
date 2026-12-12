// A sent message waiting out its undo window. It is owned here, not by the composer: it needs only the
// snapshot taken at Send, so closing, replacing or unmounting the composer never cancels it. Only Undo does.
// If the send fails or is undone while no composer is on screen, the message is reopened from this
// in-memory snapshot: the text is never dropped, whatever happens to the Drafts copy.
import { tr } from "#lib/locale.svelte";
import { userMessage } from "./errors";
import { showUndoSendToast } from "./compose-undo";
import type { ComposeHandoff } from "./compose-handoff";
import type { ComposeDraft } from "./format";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { createUndoSend, UNDO_SEND_MS } from "./undo-send";
import { claimSend } from "./pending-registry";
import type { DraftRef, ForwardAttachments, MessageRef } from "./types";

export interface PendingSendInput {
  draft: ComposeDraft;
  recipients: { to: string[]; cc: string[]; bcc: string[] };
  content: { html: string; text: string; attachments: { path: string }[]; forward: ForwardAttachments | null };
  identityId: string | null;
  /** The final draft, left by the pre-send save. The backend removes it after success; nothing replaces it meanwhile. */
  saved: DraftRef | null;
  /** What the composer needs to come back exactly as it was (see compose-handoff.ts). */
  restore: Pick<ComposeHandoff, "files" | "forwarded" | "signatureId" | "signatureTouched" | "showCcBcc">;
  /** Whether the send started from the inline composer (reopens inline if its reader host is still open). */
  inline?: boolean;
  /** The reader message that hosted the inline composer. */
  hostRef?: MessageRef | null;
}

export interface PendingSend {
  /** Client id of this send (messages that were never saved have no draft reference to key on). */
  id: string;
  result: Promise<"sent" | "cancelled">;
  cancel(): boolean;
  /** The composer is gone: failures and Undo are handled here from now on. */
  detach(): void;
}

/** One ownership set covers preparation, the undo window and delivery. */
const live = new Set<object>();
let closing = false;
export const QUIT_WAIT_EN = "A message is sending. Wait 5 seconds and try quitting again.";
export const QUIT_WAIT_ES = "Hay un correo saliendo. Aguarda 5 segundos e intenta salir de nuevo.";

export function isSendBusy(): boolean { return live.size > 0; }
export function beginClosing(): boolean {
  if (closing || isSendBusy()) return false;
  closing = true;
  return true;
}
export function endClosing(): void { closing = false; }

/** Register synchronously before the first preparation await. */
export function preparePendingSend(): { complete(handle: PendingSend | null): void } | null {
  if (closing) return null;
  const entry = {};
  live.add(entry);
  return { complete: () => { live.delete(entry); } };
}

/** Null when the draft is already claimed by another send: nothing was started. */
export function startPendingSend(input: PendingSendInput, onDispatch: () => void = () => {}, prepared = false): PendingSend | null {
  if (closing && !prepared) return null;
  let detached = false;
  // Claimed synchronously: from this moment the draft can be neither opened nor sent again.
  const claim = claimSend(input.saved);
  if (!claim) return null;

  const undo = createUndoSend(async (dispatch: () => Promise<void>) => {
    onDispatch();
    await dispatch();
  }, UNDO_SEND_MS);
  const toast = showUndoSendToast(() => undo.cancel());
  // SMTP goes out from the snapshot; no IMAP work is awaited (the backend removes the draft after success).
  const result = undo
    .start(async () => mail.send(input.draft, input.recipients, input.content, input.identityId, input.saved))
    .finally(() => {
      toasts.dismiss(toast);
      claim.release();
    });

  const entry = {};
  live.add(entry);
  void result.then(() => live.delete(entry), () => live.delete(entry));

  const reopen = (uncertain: boolean) => {
    const inline = input.inline ?? false;
    mail.restoreUnsent({
      draft: { ...input.draft, resume: null },
      handoff: { ...input.restore, html: input.content.html, identityId: input.identityId, saved: input.saved, savedKey: null, imagesBlocked: false, ...(uncertain ? { uncertain } : {}) },
      inline,
      hostRef: input.hostRef ?? (inline ? (input.draft.source ?? input.draft.forward?.ref ?? null) : null),
    });
  };
  void result.then(
    (outcome) => {
      if (detached && outcome === "cancelled") reopen(false);
    },
    (e) => {
      if (!detached) return;
      toasts.error(tr(`Could not send the message: ${userMessage(e)}. It is open again so you can send or save it.`, `No se pudo enviar el mensaje: ${userMessage(e)}. Se abrió de nuevo para que lo envíes o lo guardes.`));
      reopen(true);
    },
  );
  return { id: claim.id, result, cancel: () => undo.cancel(), detach: () => { detached = true; } };
}
