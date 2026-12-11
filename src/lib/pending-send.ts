// A sent message waiting out its undo window. It is owned here, not by the composer: it needs only the
// snapshot taken at Send, so closing, replacing or unmounting the composer never cancels it. Only Undo does.
import { tr } from "#lib/locale.svelte";
import { api } from "./api";
import { userMessage } from "./errors";
import { showUndoSendToast } from "./compose-undo";
import type { ComposeDraft } from "./format";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { createUndoSend, UNDO_SEND_MS } from "./undo-send";
import type { DraftRef, ForwardAttachments, OutgoingMessage } from "./types";

export interface PendingSendInput {
  draft: ComposeDraft;
  recipients: { to: string[]; cc: string[]; bcc: string[] };
  content: { html: string; text: string; attachments: { path: string }[]; forward: ForwardAttachments | null };
  identityId: string | null;
  saved: DraftRef | null;
  /** The same message as a draft, to keep it in Drafts when nobody is left to show it. */
  message: OutgoingMessage;
}

export interface PendingSend {
  result: Promise<"sent" | "cancelled">;
  cancel(): boolean;
  /** The composer is gone: failures and Undo are handled here from now on. */
  detach(): void;
}

/** Keeps the message in Drafts; returns its reference (null when the server gave none), or undefined on failure. */
async function keepInDrafts(input: PendingSendInput): Promise<DraftRef | null | undefined> {
  try {
    const saved = await mail.withRole(input.message.accountId, () => api.saveDraft(input.message, input.saved));
    void mail.draftsChanged(input.message.accountId);
    return saved.draft;
  } catch {
    return undefined;
  }
}

export function startPendingSend(input: PendingSendInput, onDispatch: () => void = () => {}): PendingSend {
  let detached = false;
  const undo = createUndoSend(async (dispatch: () => Promise<void>) => {
    onDispatch();
    await dispatch();
  }, UNDO_SEND_MS);
  const toast = showUndoSendToast(() => undo.cancel());
  const result = undo
    .start(() => mail.send(input.draft, input.recipients, input.content, input.identityId, input.saved))
    .finally(() => toasts.dismiss(toast));
  void result.then(
    async (outcome) => {
      if (!detached || outcome !== "cancelled") return;
      // Undo with no composer on screen: bring the message back for editing.
      const saved = await keepInDrafts(input);
      if (saved === undefined) {
        toasts.error(tr("Sending was undone, but the message could not be saved as a draft.", "Se deshizo el envío, pero no se pudo guardar el mensaje como borrador."));
      } else if (saved && !mail.compose) {
        await mail.resumeDraft(saved);
      } else {
        toasts.info(tr("Sending was undone. The message is in Drafts.", "Se deshizo el envío. El mensaje está en Borradores."));
      }
    },
    async (e) => {
      if (!detached) return;
      const saved = await keepInDrafts(input);
      toasts.error(saved === undefined
        ? tr(`Could not send the message: ${userMessage(e)}. It could not be saved as a draft either.`, `No se pudo enviar el mensaje: ${userMessage(e)}. Tampoco se pudo guardar como borrador.`)
        : tr(`Could not send the message: ${userMessage(e)}. It was kept in Drafts.`, `No se pudo enviar el mensaje: ${userMessage(e)}. Se conservó en Borradores.`));
    },
  );
  return { result, cancel: () => undo.cancel(), detach: () => { detached = true; } };
}
