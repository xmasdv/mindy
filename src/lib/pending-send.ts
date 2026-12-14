// A sent message waiting out its undo window, then delivered. It is owned here, not by the composer: the composer
// closes at Send and nothing it does afterwards (unmounting, another message opening) cancels the send. Only Undo does.
// The message needs the snapshot taken at Send plus the draft its last save left behind, which it waits for in the
// background. If the send fails or is undone, the message reopens from that snapshot: the text is never dropped.
import { t, tFor } from "#lib/i18n";
import { userMessage } from "./errors";
import { showUndoSendToast } from "./compose-undo";
import type { ComposeHandoff } from "./compose-handoff";
import type { ComposeDraft, ForwardChip } from "./format";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { createUndoSend, UNDO_SEND_MS } from "./undo-send";
import { claimSend } from "./pending-registry";
import { sameRef, type AttachmentFile, type DraftRef, type ForwardAttachments, type MessageRef } from "./types";

/** The composer's draft once its last save, if one was in flight, has finished. */
export interface SendSource {
  /** The server draft: removed after the message is accepted, and where forwarded attachments are read. */
  saved: DraftRef | null;
  forward: ComposeDraft["forward"];
  /** Local files still to attach, and the attachment chips of the server draft. */
  files: AttachmentFile[];
  forwarded: ForwardChip[];
  /** The last save could not read its attachments back: they cannot be sent from it. */
  stale: boolean;
}

export interface PendingSendInput {
  /** The composer's draft at Send: recipients, subject, mode and the message it answers. */
  draft: ComposeDraft;
  recipients: { to: string[]; cc: string[]; bcc: string[] };
  /** The body as it stood at Send. */
  body: { html: string; text: string };
  identityId: string | null;
  /** The server draft known at Send; claimed synchronously so it cannot be opened or sent again meanwhile. */
  saved: DraftRef | null;
  /** Snapshot of local files and forwarded attachment chips at Send, used if settling an in-flight save rejects. */
  files?: AttachmentFile[];
  forwarded?: ForwardChip[];
  /** Resolves once the composer's last save (if one was in flight) has finished. Rejections are caught here. */
  source: Promise<SendSource>;
  /** What the composer needs besides the source to come back exactly as it was (see compose-handoff.ts). */
  restore: Pick<ComposeHandoff, "signatureId" | "signatureTouched" | "showCcBcc">;
  /** Whether the send started from the inline composer (reopens inline if its reader host is still open). */
  inline?: boolean;
  /** The reader message that hosted the inline composer. */
  hostRef?: MessageRef | null;
}

export interface PendingSend {
  /** "sent" or "cancelled". Rejects when the send failed; the message is reopened either way. */
  result: Promise<"sent" | "cancelled">;
  cancel(): boolean;
}

/** The send never reached the server, so the message reopens without the uncertain-delivery warning. */
class SendNotStarted extends Error {}

/** One ownership set covers the undo window and delivery: the quit guard waits for all of it. */
const live = new Set<object>();
let closing = false;
export const QUIT_WAIT_EN = tFor("en", "send.quitWait");
export const QUIT_WAIT_ES = tFor("es-419", "send.quitWait");

export function isSendBusy(): boolean { return live.size > 0; }
export function isClosing(): boolean { return closing; }
export function beginClosing(): boolean {
  if (closing || isSendBusy()) return false;
  closing = true;
  return true;
}
export function endClosing(): void { closing = false; }

/** Null when the draft is already claimed by another send, or the app is quitting: nothing was started. */
export function startPendingSend(input: PendingSendInput): PendingSend | null {
  if (closing) return null;
  let claim = claimSend(input.saved);
  if (!claim) return null;
  const entry = {};
  live.add(entry);
  let ended = false;
  // A save in flight may have replaced the draft: the claim moves to the one the send will remove.
  // `settled` never rejects: a failed settle falls back to the snapshot taken at Send so reopen never loses the message.
  const settled: Promise<SendSource & { settleFailed?: unknown }> = input.source.then(
    (source) => {
      if (!ended && !sameRef(source.saved, input.saved)) {
        claim?.release();
        claim = claimSend(source.saved);
      }
      return source;
    },
    (settleFailed: unknown) => ({
      saved: input.saved,
      forward: input.draft.forward,
      files: input.files ?? [],
      forwarded: input.forwarded ?? [],
      stale: false,
      settleFailed,
    }),
  );

  const undo = createUndoSend<() => Promise<void>>((run) => run(), UNDO_SEND_MS);
  const toast = showUndoSendToast(() => undo.cancel());
  const result = undo
    .start(async () => {
      const source = await settled;
      if ("settleFailed" in source && source.settleFailed !== undefined) {
        throw new SendNotStarted(userMessage(source.settleFailed));
      }
      if (source.stale) throw new SendNotStarted(t("compose.error.attachmentsReadback"));
      if (!claim) throw new SendNotStarted(t("send.pending"));
      await mail.send(input.draft, input.recipients, contentOf(input, source), input.identityId, source.saved);
    })
    .finally(() => {
      toasts.dismiss(toast);
    });

  // Undo, or a failure, brings the message back once its final draft is known.
  const reopen = (uncertain: boolean) => settled.then((source) => {
    const inline = input.inline ?? false;
    mail.restoreUnsent({
      draft: { ...input.draft, forward: source.forward, resume: null },
      handoff: {
        ...input.restore,
        html: input.body.html,
        identityId: input.identityId,
        files: source.files,
        forwarded: source.forwarded,
        saved: source.saved,
        savedKey: null,
        imagesBlocked: false,
        ...(source.stale ? { attachmentsStale: true } : {}),
        ...(uncertain ? { uncertain } : {}),
      },
      inline,
      hostRef: input.hostRef ?? (inline ? (input.draft.source ?? source.forward?.ref ?? null) : null),
    });
  });

  // Ownership (quit guard + draft claim) lasts until the outcome is fully handled: delivered, or reopened after settle.
  const settledOutcome = result
    .then(
      (outcome) => (outcome === "cancelled" ? reopen(false) : undefined),
      (e: unknown) => {
        const reason = e instanceof SendNotStarted ? e.message : userMessage(e);
        toasts.error(t("send.failedReopened", { reason }));
        return reopen(!(e instanceof SendNotStarted));
      },
    )
    .finally(() => {
      ended = true;
      claim?.release();
      claim = null;
      live.delete(entry);
    });
  void settledOutcome;
  return { result, cancel: () => undo.cancel() };
}

/** What goes out: the body as it was at Send, and the attachments as the settled draft holds them. */
function contentOf(input: PendingSendInput, source: SendSource): { html: string; text: string; attachments: { path: string }[]; forward: ForwardAttachments | null } {
  const forward = source.forward;
  return {
    html: input.body.html,
    text: input.body.text,
    attachments: source.files.map((f) => ({ path: f.path })),
    forward: forward && source.forwarded.length
      ? { message: forward.ref, indexes: source.forwarded.map((f) => f.index) }
      : null,
  };
}
