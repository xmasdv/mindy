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
import { registerSend } from "./pending-registry";
import { refKey, type DraftRef, type ForwardAttachments } from "./types";

export interface PendingSendInput {
  draft: ComposeDraft;
  recipients: { to: string[]; cc: string[]; bcc: string[] };
  content: { html: string; text: string; attachments: { path: string }[]; forward: ForwardAttachments | null };
  identityId: string | null;
  /** The draft known when Send was pressed. */
  saved: DraftRef | null;
  /** Resolves to the draft after the edits made before Send were flushed to Drafts (never rejects). */
  settled?: Promise<DraftRef | null>;
  /** What the composer needs to come back exactly as it was (see compose-handoff.ts). */
  restore: Pick<ComposeHandoff, "files" | "forwarded" | "signatureId" | "signatureTouched" | "showCcBcc">;
}

export interface PendingSend {
  /** Client id of this send (messages that were never saved have no draft reference to key on). */
  id: string;
  result: Promise<"sent" | "cancelled">;
  cancel(): boolean;
  /** The composer is gone: failures and Undo are handled here from now on. */
  detach(): void;
}

export function startPendingSend(input: PendingSendInput, onDispatch: () => void = () => {}): PendingSend {
  let detached = false;
  const { id, keys, done } = registerSend();
  let current = input.saved;
  if (current) keys.add(refKey(current));
  /** The draft the send must remove afterwards: the one left by the flush of the last edits, if any. */
  const draftNow = async () => {
    const flushed = await (input.settled ?? Promise.resolve(current)).catch(() => current);
    current = flushed ?? current;
    if (current) keys.add(refKey(current));
    return current;
  };
  void draftNow();

  const undo = createUndoSend(async (dispatch: () => Promise<void>) => {
    onDispatch();
    await dispatch();
  }, UNDO_SEND_MS);
  const toast = showUndoSendToast(() => undo.cancel());
  const result = undo
    .start(async () => mail.send(input.draft, input.recipients, input.content, input.identityId, await draftNow()))
    .finally(() => {
      toasts.dismiss(toast);
      done();
    });

  const reopen = async () => {
    const saved = await draftNow();
    mail.restoreUnsent({
      draft: { ...input.draft, resume: null },
      handoff: { ...input.restore, html: input.content.html, identityId: input.identityId, saved, savedKey: null, imagesBlocked: false },
    });
  };
  void result.then(
    async (outcome) => {
      if (detached && outcome === "cancelled") await reopen();
    },
    async (e) => {
      if (!detached) return;
      toasts.error(tr(`Could not send the message: ${userMessage(e)}. It is open again so you can send or save it.`, `No se pudo enviar el mensaje: ${userMessage(e)}. Se abrió de nuevo para que lo envíes o lo guardes.`));
      await reopen();
    },
  );
  return { id, result, cancel: () => undo.cancel(), detach: () => { detached = true; } };
}
