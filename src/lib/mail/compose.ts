// The bridge between the mail store and the composers: starting replies/forwards from the open
// message, resuming drafts, and sending.
import { api } from "../api";
import { userMessage } from "../errors";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { putHandoff, type ComposeHandoff } from "../compose-handoff";
import { isSendPending, SEND_PENDING_EN, SEND_PENDING_ES } from "../pending-registry";
import { resumedDraft } from "../drafts";
import { emptyDraft, forwardDraft, replyDraft, type ComposeDraft } from "../format";
import { RolePromptCancelled } from "../special-folders";
import { refKey, type DraftRef, type ForwardAttachments } from "../types";
import type { MailStore } from "../store.svelte";

export function startCompose(s: MailStore, mode: "new" | "reply" | "replyAll" | "forward") {
  if (s.compose) return;
  const account = s.activeAccount ?? s.currentAccount ?? s.accounts[0];
  if (!account) {
    s.addAccountOpen = true;
    return;
  }
  if (mode === "new") {
    s.composeInline = false;
    s.compose = emptyDraft(account.id);
    return;
  }
  // Replies and forwards answer the message in the reader (its detail carries its ref).
  const detail = s.detail;
  if (!detail) return;
  s.composeInline = true;
  s.compose = mode === "forward" ? forwardDraft(account, detail) : replyDraft(account, detail, mode === "replyAll");
}

/** Opens a row if needed, then starts a reply/forward on it (context menu on a row that is not open). */
export async function composeFor(s: MailStore, key: string, mode: "reply" | "replyAll" | "forward") {
  if (s.openKey !== key || !s.detail) await s.open(key);
  if (s.openKey === key && s.detail) startCompose(s, mode);
}

/** Moves the open inline composer to the modal one, which starts from `draft` (carrying the work in progress). */
export function popOutCompose(s: MailStore, draft: ComposeDraft) {
  s.composeInline = false;
  s.compose = draft;
}

/** A message whose send was undone or failed after its composer was gone: it comes back as it was written. */
export interface UnsentMessage {
  draft: ComposeDraft;
  handoff: ComposeHandoff;
}

function openUnsent(s: MailStore, message: UnsentMessage) {
  putHandoff(message.handoff);
  s.composeInline = false;
  s.compose = message.draft;
}

/** Reopens an unsent message in the modal composer; if another composer is open it opens when that one closes. */
export function restoreUnsent(s: MailStore, message: UnsentMessage) {
  if (s.compose) {
    s.unsent.push(message);
    toasts.info(tr(
      "A message that was not sent will open when you close this one.",
      "Un mensaje que no se envió se abrirá cuando cierres este.",
    ));
    return;
  }
  openUnsent(s, message);
}

/** Closes whichever composer is open; an unsent message waiting for it opens next. */
export function closeCompose(s: MailStore) {
  s.compose = null;
  s.composeInline = false;
  const next = s.unsent.shift();
  if (next) openUnsent(s, next);
}

/** Opens a server draft in the composer (its recipients, subject, body, identity, attachments). */
export async function resumeDraft(s: MailStore, draft: DraftRef) {
  if (isSendPending(draft)) {
    toasts.info(tr(SEND_PENDING_EN, SEND_PENDING_ES));
    return;
  }
  if (s.compose) {
    toasts.info(tr("Close the message you are writing before opening a draft.", "Cierra el mensaje que estás redactando antes de abrir un borrador."));
    return;
  }
  try {
    // Remote images stay blocked until the user approves them, as in the reader.
    const detail = await api.getDraft(draft, false);
    // A send may have claimed the draft while it was being fetched.
    if (isSendPending(draft)) {
      toasts.info(tr(SEND_PENDING_EN, SEND_PENDING_ES));
      return;
    }
    if (s.compose) return;
    s.composeInline = false;
    s.compose = resumedDraft(draft.accountId, detail);
  } catch (e) {
    toasts.error(tr(`Could not open the draft: ${userMessage(e)}`, `No se pudo abrir el borrador: ${userMessage(e)}`));
  }
}

/** The Drafts folder changed on the server; refresh what is on screen. */
export async function draftsChanged(s: MailStore, accountId: string) {
  const drafts = s.folders[accountId]?.find((f) => f.role === "drafts");
  if (!drafts) return;
  void s.refreshStatus(accountId, [drafts.path]);
  if (s.current?.accountId === accountId && s.current.folder === drafts.path) await s.refresh();
}

export async function send(
  s: MailStore,
  draft: ComposeDraft,
  recipients: { to: string[]; cc: string[]; bcc: string[] },
  content: { html: string; text: string; attachments: { path: string }[]; forward: ForwardAttachments | null },
  identityId: string | null = null,
  saved: DraftRef | null = null,
) {
  // The copy of a sent message goes to Sent; ask for it before sending, never after.
  if (!(await s.ensureRole(draft.accountId, "sent"))) throw new RolePromptCancelled("sent");
  // A reply tells the backend which message it answers: it stores \Answered there after the send.
  const source = (draft.mode === "reply" || draft.mode === "replyAll") && draft.source ? draft.source : null;
  const sent = await api.sendMessage({
    accountId: draft.accountId,
    identityId,
    to: recipients.to,
    cc: recipients.cc,
    bcc: recipients.bcc,
    subject: draft.subject,
    body: content.text,
    html: content.html,
    inReplyTo: draft.inReplyTo,
    references: draft.references,
    attachments: content.attachments,
    forwardAttachments: content.forward ?? undefined,
    draft: saved,
    source,
  });
  toasts.success(tr("Message sent", "Mensaje enviado"));
  if (saved !== null) void s.draftsChanged(draft.accountId);
  // The list shows "replied" only when the server stored the flag, and only on the message that was answered.
  if (source && sent.answered === "stored") {
    const row = s.find(refKey(source));
    if (row) row.answered = true;
  } else if (source && sent.answered === "failed") {
    toasts.info(tr("Sent, but the original message could not be marked as replied.", "Enviado, pero no se pudo marcar el mensaje original como respondido."));
  }
}
