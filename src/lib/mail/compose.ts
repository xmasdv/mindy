// The bridge between the mail store and the composers: starting replies/forwards from the open
// message, resuming drafts, and sending.
import { api } from "../api";
import { userMessage } from "../errors";
import { t } from "#lib/i18n";
import { toasts } from "../toast.svelte";
import { isSendPending } from "../pending-registry";
import { isClosing } from "../pending-send";
import { clearComposeWindow, findWindowEditingDraft } from "../compose-windows";
import { resumedDraft } from "../drafts";
import { emptyDraft, forwardDraft, replyDraft, type ComposeDraft } from "../format";
import { RolePromptCancelled } from "../special-folders";
import { refKey, refOf, sameRef, type Account, type DraftRef, type ForwardAttachments, type SpecialRole } from "../types";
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
  if (s.composer.draft) {
    if (mode === "new") {
      if (!account) {
        s.ui.openAddAccount();
        return;
      }
      void api.openComposeWindow(account.id).catch((e) => toasts.error(userMessage(e)));
    }
    return;
  }
  if (!account) {
    s.ui.openAddAccount();
    return;
  }
  if (mode === "new") {
    s.composer.openModal(emptyDraft(account.id));
    return;
  }
  // Replies and forwards answer the message in the reader (its detail carries its ref).
  const detail = s.reader.detail;
  if (!detail) return;
  s.composer.openInline(mode === "forward" ? forwardDraft(account, detail) : replyDraft(account, detail, mode === "replyAll"));
}

/** Opens a row if needed, then starts a reply/forward on it (context menu on a row that is not open). */
export async function composeFor(s: ComposeContext, key: string, mode: "reply" | "replyAll" | "forward") {
  if (s.reader.openKey !== key || !s.reader.detail) await s.open(key);
  if (s.reader.openKey === key && s.reader.detail) startCompose(s, mode);
}

/** Moves the open inline composer to the modal one, which starts from `draft` (carrying the work in progress). */
export function popOutCompose(s: ComposeContext, draft: ComposeDraft) {
  s.composer.openModal(draft);
}

/** Whether the reader is currently hosting the message an inline composer belongs to. */
function canHostInline(reader: ReaderStore, message: UnsentMessage): boolean {
  if (!message.inline) return false;
  if (reader.openKey === null || reader.detailLoading || reader.detailError !== null || !reader.detail) return false;
  const host = message.hostRef ?? message.draft.source ?? message.draft.forward?.ref ?? null;
  return host ? sameRef(refOf(reader.detail), host) : true;
}

/** Reopens an unsent message in its original mode (or modal if the inline host is gone); queues behind an open composer. */
export function restoreUnsent(s: ComposeContext, message: UnsentMessage) {
  if (s.composer.restoreUnsent(message, (m) => canHostInline(s.reader, m))) return;
  toasts.info(t("mail.compose.unsentQueued"));
}

/** Closes whichever composer is open; an unsent message waiting for it opens next. */
export function closeCompose(s: ComposeContext) {
  s.composer.close((m) => canHostInline(s.reader, m));
}

/** Opens a server draft in the composer (its recipients, subject, body, identity, attachments). */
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
  if (s.composer.draft) {
    toasts.info(t("mail.compose.closeBeforeDraft"));
    return;
  }
  try {
    // Remote images stay blocked until the user approves them, as in the reader.
    const detail = await api.getDraft(draft, false);
    // A send may have claimed the draft while it was being fetched.
    if (isSendPending(draft)) {
      toasts.info(t("send.pending"));
      return;
    }
    if (s.composer.draft) return;
    s.composer.openModal(resumedDraft(draft.accountId, detail));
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
  if (saved !== null) void s.draftsChanged(draft.accountId);
  // The list shows "replied" only when the server stored the flag, and only on the message that was answered.
  if (source && sent.answered === "stored") {
    const row = s.list.find(refKey(source));
    if (row) row.answered = true;
  } else if (source && sent.answered === "failed") {
    toasts.info(t("mail.compose.sentNotAnswered"));
  }
}
