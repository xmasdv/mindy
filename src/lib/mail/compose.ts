// The bridge between the mail store and the composers: starting replies/forwards from the open
// message, resuming drafts, and sending.
import { api } from "../api";
import { userMessage } from "../errors";
import { t } from "#lib/i18n";
import { toasts } from "../toast.svelte";
import { isSendPending } from "../pending-registry";
import { isClosing } from "../pending-send";
import { clearComposeWindow, findWindowEditingDraft, openComposeWithHandoff, setComposeWindowDraft } from "../compose-windows";
import type { ComposeHandoff } from "../compose-handoff";
import { emptyDraft, formatAddress, forwardDraft, replyDraft, type ComposeDraft } from "../format";
import { mailtoDraft } from "../os-open";
import { RolePromptCancelled } from "../special-folders";
import { afterAcceptedSend } from "../contacts/after-send";
import { refKey, refOf, sameRef, type Account, type Address, type DraftRef, type ForwardAttachments, type MailtoDraft, type SpecialRole } from "../types";
import type { AccountsStore } from "../stores/accounts.svelte";
import type { ComposeStore, UnsentMessage } from "../stores/compose.svelte";
import type { ListStore } from "../stores/list.svelte";
import type { ReaderStore } from "../stores/reader.svelte";
import type { UiStore } from "../stores/ui.svelte";

/** What the compose flow reads and writes: the composers, the open message, and the account and list flows it uses. */
export interface ComposeContext {
  readonly accounts: AccountsStore;
  readonly composer: ComposeStore;
  readonly list: ListStore;
  readonly reader: ReaderStore;
  readonly ui: UiStore;
  readonly activeAccount: Account | null;
  readonly currentAccount: Account | null;
  ensureRole(accountId: string, role: SpecialRole, load?: boolean): Promise<boolean>;
  open(key: string): Promise<void>;
  refresh(): Promise<void>;
  refreshStatus(accountId: string, paths?: string[]): Promise<void>;
  draftsChanged(accountId: string): Promise<void>;
  resumeDraft(draft: DraftRef): Promise<void>;
}

export type { UnsentMessage };

export function startCompose(s: ComposeContext, mode: "new" | "reply" | "replyAll" | "forward") {
  if (isClosing()) return;
  const account = s.activeAccount ?? s.currentAccount ?? s.accounts.items[0];
  if (!account) {
    s.ui.openAddAccount();
    return;
  }
  if (mode === "new") {
    void api.openComposeWindow(account.id).catch((e) => toasts.error(userMessage(e)));
    return;
  }
  if (s.composer.draft) return;
  // Replies and forwards answer the message in the reader (its detail carries its ref).
  const detail = s.reader.detail;
  if (!detail) {
    // Asked for while the message is still loading: reply as soon as it is on screen.
    if (s.reader.openKey !== null && s.reader.detailLoading) s.reader.whenLoaded(() => startCompose(s, mode));
    return;
  }
  s.composer.openInline(mode === "forward" ? forwardDraft(account, detail) : replyDraft(account, detail, mode === "replyAll"));
}

/** Opens a standalone compose window pre-addressed to `address` without touching the inline reply composer. */
export function composeTo(s: ComposeContext, address: Address) {
  if (isClosing()) return;
  const account = s.activeAccount ?? s.currentAccount ?? s.accounts.items[0];
  if (!account) {
    toasts.error(t("contacts.card.noAccount"));
    return;
  }
  const draft = { ...emptyDraft(account.id), to: formatAddress(address) };
  void openComposeWithHandoff({ draft, handoff: null }).catch((e) => toasts.error(userMessage(e)));
}

/** Opens a standalone compose window pre-filled from a `mailto:` link. Never auto-sends. */
export function composeMailto(s: ComposeContext, mailto: MailtoDraft) {
  if (isClosing()) return;
  const account = s.activeAccount ?? s.currentAccount ?? s.accounts.items[0];
  if (!account) {
    toasts.info(t("osOpen.noAccount"));
    return;
  }
  const draft = mailtoDraft(account.id, mailto);
  void openComposeWithHandoff({ draft, handoff: null }).catch((e) => toasts.error(userMessage(e)));
}

/** Opens a row if needed, then starts a reply/forward on it (context menu on a row that is not open). */
export async function composeFor(s: ComposeContext, key: string, mode: "reply" | "replyAll" | "forward") {
  if (s.reader.openKey !== key || !s.reader.detail) await s.open(key);
  if (s.reader.openKey === key && s.reader.detail) startCompose(s, mode);
}

/** Moves the open inline composer to a compose window, resolving only after the window acknowledges it. */
export function popOutCompose(s: ComposeContext, draft: ComposeDraft, handoff: ComposeHandoff): Promise<string> {
  return openComposeWithHandoff({ draft, handoff });
}

/** Whether the reader is currently hosting the message an inline composer belongs to. */
function canHostInline(reader: ReaderStore, message: UnsentMessage): boolean {
  if (!message.inline) return false;
  if (reader.openKey === null || reader.detailLoading || reader.detailError !== null || !reader.detail) return false;
  const host = message.hostRef ?? message.draft.source ?? message.draft.forward?.ref ?? null;
  return host ? sameRef(refOf(reader.detail), host) : true;
}

function reopenInWindow(m: UnsentMessage) {
  void openComposeWithHandoff({ draft: m.draft, handoff: m.handoff }).catch((e) => toasts.error(userMessage(e)));
}

/** Reopens an unsent message in its original mode (or a compose window if the inline host is gone); queues behind an open inline composer. */
export function restoreUnsent(s: ComposeContext, message: UnsentMessage) {
  if (s.composer.restoreUnsent(message, (m) => canHostInline(s.reader, m), reopenInWindow)) return;
  toasts.info(t("mail.compose.unsentQueued"));
}

/** Closes whichever inline composer is open; an unsent message waiting for it opens next. */
export function closeCompose(s: ComposeContext) {
  s.composer.close((m) => canHostInline(s.reader, m), reopenInWindow);
}

/** Opens a server draft in its own compose window (or focuses the window already editing it). */
export async function resumeDraft(s: ComposeContext, draft: DraftRef) {
  if (isSendPending(draft)) {
    toasts.info(t("send.pending"));
    return;
  }
  const editingWindow = findWindowEditingDraft(draft);
  if (editingWindow) {
    const focused = await api.focusComposeWindow(editingWindow).catch(() => false);
    if (focused) return;
    clearComposeWindow(editingWindow);
  }
  try {
    const label = await api.openComposeWindow(draft.accountId, {
      draftFolder: draft.folder,
      draftUid: draft.uid,
      draftUidValidity: draft.uidValidity,
    });
    setComposeWindowDraft(label, draft);
  } catch (e) {
    toasts.error(t("mail.compose.openDraftFailed", { reason: userMessage(e) }));
  }
}

/** The Drafts folder changed on the server; refresh what is on screen. */
export async function draftsChanged(s: ComposeContext, accountId: string) {
  const drafts = s.accounts.folders[accountId]?.find((f) => f.role === "drafts");
  if (!drafts) return;
  void s.refreshStatus(accountId, [drafts.path]);
  if (s.list.current?.accountId === accountId && s.list.current.folder === drafts.path) await s.refresh();
}

export async function send(
  s: ComposeContext,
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
  toasts.success(t("mail.compose.sent"));
  // Only here: the server accepted the message. Undo and failures never reach this line.
  void afterAcceptedSend({
    to: recipients.to,
    cc: recipients.cc,
    bcc: recipients.bcc,
    reply: draft.mode === "reply" || draft.mode === "replyAll",
    own: s.accounts.items.filter((a) => a.id === draft.accountId).map((a) => a.email),
  });
  if (saved !== null) void s.draftsChanged(draft.accountId);
  // The list shows "replied" only when the server stored the flag, and only on the message that was answered.
  if (source && sent.answered === "stored") {
    const row = s.list.find(refKey(source));
    if (row) row.answered = true;
  } else if (source && sent.answered === "failed") {
    toasts.info(t("mail.compose.sentNotAnswered"));
  }
}
