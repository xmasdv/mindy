// The compose state and behaviour shared by the modal composer and the inline reply: recipients,
// subject, sender and signature, the editor and its server draft, attachments, the send with its
// undo window, and closing. The two shells only lay it out.
import type { Editor } from "@tiptap/core";
import { untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { api, isTauri } from "#lib/api";
import { userMessage } from "#lib/errors";
import { applySignature, composeHtml, inlineImageBytes, refreshRawSignatures, removeMissingRawSignatures } from "#lib/editor/extensions";
import { encodedSize, sizeLevel } from "#lib/compose-size";
import { signatureKindFor } from "#lib/signatures";
import { emptyDraft, formatSize, invalidRecipients, parseAddressList, type ComposeDraft, type ForwardChip } from "#lib/format";
import { plainTextToHtml } from "#lib/os-open";
import { mail } from "#lib/store.svelte";
import { startPendingSend, type SendSource } from "#lib/pending-send";
import { isSendPending } from "#lib/pending-registry";
import { createHandoffId, type HandoffSendPayload } from "#lib/compose-windows";
import { takeHandoff, type ComposeHandoff } from "#lib/compose-handoff";
import { parseSender, senderOptions, senderValue, showSender } from "#lib/compose-sender";
import { AUTOSAVE_DELAY_MS, createAutosave, createDraftBinding, discardDraft, saveBeforeClose, validRecipients } from "#lib/drafts";
import { detectForgottenAttachment, loadForgottenAttachmentCheck } from "#lib/forgotten-attachment";
import { toasts } from "#lib/toast.svelte";
import { t, tp } from "#lib/i18n";
import { IdentitySelection, type IdentitySelectionState } from "#lib/identity-selection";
import { refOf, type AttachmentFile, type DraftRef, type MessageRef, type OutgoingMessage } from "#lib/types";

/** Same limit the backend enforces on the attachments of one message. */
const MAX_ATTACHMENT_BYTES = 25 * 1024 * 1024;

function uncertainWarning(): string {
  return t("compose.uncertainDelivery");
}

export interface ComposeControllerOptions {
  windowMode?: boolean;
  handoff?: ComposeHandoff | null;
  onClose?: () => void;
  onHandoffSend?: (payload: HandoffSendPayload) => Promise<void>;
  onDraftsChanged?: (accountId: string) => void;
  onDraftRefChanged?: (draft: DraftRef | null) => void;
}

/**
 * One composer's work. `inline` is the reply written in the reader; otherwise it is the modal (or standalone window).
 * While an inline reply is open the modal stays idle (`active` is false) and the reader's composer does the work.
 * Shells read the state, bind the inputs and call the methods; they hold no compose logic of their own.
 */
export class ComposeController {
  readonly inline: boolean;
  readonly windowMode: boolean;
  readonly active: boolean;
  private readonly options?: ComposeControllerOptions;
  private readonly start: ComposeDraft;
  /** A reply moved out of the inline composer (or an undone send) arrives with its work in progress. */
  private readonly handoff: ComposeHandoff | null;
  /** The reader message hosting this inline composer, captured while it is on screen. */
  private readonly hostRef: MessageRef | null;

  // Placeholders: the constructor seeds every field from the draft.
  draft = $state<ComposeDraft>(emptyDraft(""));
  showCcBcc = $state(false);
  showCc = $state(false);
  showBcc = $state(false);
  uncertain = $state(false);
  confirmRetry = $state(false);
  confirmAttachment = $state(false);
  error = $state<string | null>(null);
  /** The To input, bound by the shell so focus can return there. */
  toEl = $state<HTMLInputElement>();
  identityState = $state<IdentitySelectionState>({ accountId: "", selectedId: "", identities: [], error: null, loading: false });
  private readonly identities: IdentitySelection;

  // Rich-text body. The editor is created once the saved signatures are known, so the default signature is part of its first content.
  editor: Editor | undefined;
  editorReady = $state(false);
  initialContent = $state("");
  editorHtml = $state("");
  signatureId = $state("");
  private signatureTouched = false;

  // Attachments: files from disk, and the original's attachments when forwarding.
  files = $state<AttachmentFile[]>([]);
  forwarded = $state<ForwardChip[]>([]);
  dragging = $state(false);

  // Server draft: its UID in the Drafts folder, and what the last save contained. It belongs to one account.
  private readonly binding = createDraftBinding();
  hasDraft = $state(false);
  // Remote images of a resumed draft stay blocked until approved; saving while blocked would silently strip them.
  imagesBlocked = $state(false);
  imagesBusy = $state(false);
  draftStatus = $state<"idle" | "saving" | "saved" | "error">("idle");
  draftError = $state("");
  savedKey = $state<string | null>(null);
  closing = $state(false);
  confirm = $state<"discard" | "unsaved" | null>(null);
  private poppingOut = false;
  private attachmentsStale = false;
  private oldCopyNoted = false;
  /** Closed for good, sent, or moved to the modal composer: nothing may touch the compose state any more. */
  private finished = false;
  private closePromise: Promise<void> | null = null;
  private readonly autosave: ReturnType<typeof createAutosave>;

  readonly senders = $derived(senderOptions(mail.accounts.items, this.draft.accountId, this.identityState.identities, this.draft.mode === "new"));
  readonly senderShown = $derived(showSender(mail.accounts.items, this.identityState.identities));
  readonly senderKey = $derived(senderValue(this.draft.accountId, this.identityState.selectedId));
  readonly titles = $derived({ new: t("compose.title.new"), reply: t("compose.title.reply"), replyAll: t("compose.title.replyAll"), forward: t("compose.title.forward") });
  readonly attachmentBytes = $derived(
    this.files.reduce((sum, f) => sum + f.size, 0) + this.forwarded.reduce((sum, f) => sum + f.size, 0) + inlineImageBytes(this.editorHtml),
  );
  readonly overLimit = $derived(this.attachmentBytes > MAX_ATTACHMENT_BYTES);
  readonly sizeLevel = $derived(sizeLevel(this.attachmentBytes, MAX_ATTACHMENT_BYTES, this.files.length + this.forwarded.length));
  readonly sizeRatio = $derived(Math.min(1, this.attachmentBytes / MAX_ATTACHMENT_BYTES));
  /** Approximate size of the sent message, base64 overhead and body included. */
  readonly encodedBytes = $derived(encodedSize(this.attachmentBytes, this.editorHtml));

  constructor(initial: ComposeDraft, inline: boolean, options?: ComposeControllerOptions) {
    this.inline = inline;
    this.windowMode = options?.windowMode ?? false;
    this.options = options;
    this.active = untrack(() => this.windowMode || inline);
    this.handoff = untrack(() => options?.handoff ?? (this.inline ? takeHandoff() : null));
    this.hostRef = untrack(() => (inline && mail.reader.detail ? refOf(mail.reader.detail) : null));
    const handoff = this.handoff;
    // Local editable copy; the initial snapshot decides "dirty".
    const start = untrack(() => $state.snapshot(initial)) as ComposeDraft;
    this.start = start;
    this.draft = { ...start, references: [...start.references] };
    this.showCcBcc = handoff?.showCcBcc ?? !!(start.cc || start.bcc);
    // Inline replies show Cc and Bcc as separate rows, each only when used or asked for.
    this.showCc = !!start.cc || (handoff?.showCcBcc ?? false);
    this.showBcc = !!start.bcc || (handoff?.showCcBcc ?? false);
    this.uncertain = handoff?.uncertain ?? false;
    this.error = handoff?.uncertain ? uncertainWarning() : null;
    this.signatureId = handoff?.signatureId ?? "";
    this.signatureTouched = handoff?.signatureTouched ?? false;
    this.files = handoff ? handoff.files.map((f) => ({ ...f })) : [];
    this.forwarded = handoff ? handoff.forwarded.map((a) => ({ ...a })) : start.forward ? start.forward.attachments.map((a) => ({ ...a })) : [];
    this.imagesBlocked = handoff?.imagesBlocked ?? start.resume?.remoteImages === "blocked";
    this.attachmentsStale = handoff?.attachmentsStale ?? false;
    if (handoff) {
      if (handoff.saved) this.binding.adopt(handoff.saved, this.binding.epoch);
    } else if (start.resume) this.binding.adopt(start.resume.draft, this.binding.epoch);
    this.hasDraft = this.binding.ref !== null;

    this.identities = new IdentitySelection(api.listIdentities, (state) => { this.identityState = state; });
    this.autosave = createAutosave(() => this.saveDraft(), AUTOSAVE_DELAY_MS, () => {});

    // Edits schedule a debounced save to the server's Drafts folder.
    $effect(() => {
      const key = this.stateKey();
      untrack(() => {
        if (this.savedKey !== null && key !== this.savedKey && !this.closing) this.autosave.touch();
      });
    });
  }

  /** Everything that ends up in the draft; a different key means unsaved edits. */
  stateKey(): string {
    return JSON.stringify([
      this.draft.accountId, this.draft.to, this.draft.cc, this.draft.bcc, this.draft.subject, this.editorHtml, this.identityState.selectedId,
      this.files.map((f) => f.path), this.forwarded.map((f) => f.index),
    ]);
  }

  /** Starts the work the shell needs once it is on screen; the returned cleanup runs when it goes away. */
  mount(): (() => void) | undefined {
    if (!this.active) return undefined;
    const { start, handoff } = this;
    let alive = true;
    if (this.inline) mail.composer.setInlineCloser(async () => {
      await this.requestClose();
      return this.finished;
    });
    void this.identities.switchAccount(start.accountId).then(() => {
      const wanted = handoff ? handoff.identityId : start.resume?.identityId;
      if (!alive || !wanted) return;
      // Restoring the draft's identity is not an edit.
      const unchanged = this.savedKey !== null && this.stateKey() === this.savedKey;
      this.identities.select(wanted);
      if (unchanged) this.savedKey = this.stateKey();
    });
    void mail.ensureSignatures().then(() => {
      if (!alive) return;
      // A resumed draft already contains its signature and quote.
      const carried = handoff !== null || !!start.resume;
      const signature = carried ? null : mail.defaultSignature(start.accountId, signatureKindFor(start.mode));
      if (!handoff) this.signatureId = signature?.id ?? "";
      const bodyHtml = start.initialBody ? plainTextToHtml(start.initialBody) : "";
      this.initialContent = handoff ? handoff.html : start.resume ? start.resume.html : composeHtml(signature, start.quote, bodyHtml);
      this.editorReady = true;
    });

    // Refresh saved signatures when a standalone compose window regains focus.
    const onWindowFocus = this.windowMode && typeof window !== "undefined"
      ? () => {
          void mail.loadSignatures().then((ok) => {
            if (!alive || !ok) return;
            const validIds = new SvelteSet(mail.prefs.signatures.map((s) => s.id));
            if (this.signatureId && !validIds.has(this.signatureId)) {
              this.signatureId = "";
            }
            if (this.editor) {
              const removed = removeMissingRawSignatures(this.editor, validIds);
              if (this.signatureId && removed.includes(this.signatureId)) {
                this.signatureId = "";
              }
              refreshRawSignatures(this.editor);
            }
          });
        }
      : null;
    if (onWindowFocus) window.addEventListener("focus", onWindowFocus);

    // Files dropped on the window arrive as paths (best effort; Tauri only).
    let unlisten: (() => void) | undefined;
    if (isTauri) {
      void import("@tauri-apps/api/webview").then(async ({ getCurrentWebview }) => {
        const off = await getCurrentWebview().onDragDropEvent((event) => {
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") this.dragging = true;
          else if (payload.type === "leave") this.dragging = false;
          else if (payload.type === "drop") {
            this.dragging = false;
            void this.addDropped(payload.paths);
          }
        });
        if (alive) unlisten = off;
        else off();
      });
    }
    return () => {
      alive = false;
      if (onWindowFocus) window.removeEventListener("focus", onWindowFocus);
      if (this.inline) {
        mail.composer.setInlineCloser(null);
        // The reader went away (message deleted, folder changed): keep the work in the server draft.
        if (!this.finished) void this.autosave.flush().catch(() => {});
      }
      this.autosave.stop();
      unlisten?.();
      // Never leave a composer registered that no longer has a screen.
      if (this.inline && !this.finished) mail.closeCompose();
    };
  }

  /** The editor is up: its content is the baseline the draft is compared with. */
  handleEditorReady(ed: Editor) {
    this.editor = ed;
    this.editorHtml = ed.getHTML();
    this.savedKey = this.handoff ? (this.handoff.savedKey ?? "") : this.stateKey();
    // Replies start in the body (before the quote); others in To.
    requestAnimationFrame(() => {
      if (ed.isDestroyed) return;
      if (this.handoff) ed.commands.focus("end");
      else if (this.start.mode === "reply" || this.start.mode === "replyAll") ed.commands.focus("start");
      else this.toEl?.focus();
    });
  }

  // A row holding recipients is never hidden: they would be sent unseen.
  toggleCc() {
    this.showCc = !this.showCc || !!this.draft.cc.trim();
  }

  toggleBcc() {
    this.showBcc = !this.showBcc || !!this.draft.bcc.trim();
  }

  chooseSender(value: string) {
    const next = parseSender(value);
    if (next.accountId !== this.draft.accountId) this.chooseAccount(next.accountId);
    else this.identities.select(next.identityId);
  }

  chooseSignature(id: string) {
    this.signatureId = id;
    this.signatureTouched = true;
    if (this.editor) applySignature(this.editor, mail.prefs.signatures.find((s) => s.id === id) ?? null);
  }

  chooseAccount(accountId: string) {
    // A saved draft stays with its own account; this composer starts a new one.
    this.binding.switchAccount(accountId);
    this.draft.accountId = accountId;
    this.syncDraft();
    void this.identities.switchAccount(accountId);
    // A signature picked by hand stays; otherwise follow the new sender's default.
    if (!this.signatureTouched && this.editor) {
      const signature = mail.defaultSignature(accountId, signatureKindFor(this.draft.mode));
      this.signatureId = signature?.id ?? "";
      applySignature(this.editor, signature);
    }
  }

  /** Moves this inline reply to a compose window, keeping everything typed so far; keeps it inline if not acknowledged. */
  async popOut() {
    if (!this.inline || !this.editor || this.closing || this.finished || this.confirm || this.poppingOut) return;
    this.poppingOut = true;
    try {
      this.autosave.stop();
      await this.autosave.settle();
      if (this.closing || this.finished) return;
      const snapshot = $state.snapshot(this.draft) as ComposeDraft;
      const handoff: ComposeHandoff = {
        html: this.editor.getHTML(),
        identityId: this.identityState.selectedId || null,
        signatureId: this.signatureId,
        signatureTouched: this.signatureTouched,
        files: $state.snapshot(this.files) as AttachmentFile[],
        forwarded: $state.snapshot(this.forwarded) as ForwardChip[],
        saved: this.binding.forAccount(this.draft.accountId),
        savedKey: this.savedKey,
        showCcBcc: this.showCcBcc || this.showCc || this.showBcc,
        imagesBlocked: this.imagesBlocked,
        ...(this.uncertain ? { uncertain: this.uncertain } : {}),
      };
      await mail.popOutCompose({ ...snapshot, resume: null }, handoff);
      this.finished = true;
      mail.closeCompose();
    } catch (e) {
      this.autosave.start();
      if (this.savedKey !== null && this.stateKey() !== this.savedKey) this.autosave.touch();
      toasts.error(userMessage(e));
    } finally {
      this.poppingOut = false;
    }
  }

  private outgoing(): OutgoingMessage {
    const forward = this.draft.forward;
    return {
      accountId: this.draft.accountId,
      identityId: this.identityState.selectedId || null,
      to: validRecipients(this.draft.to),
      cc: validRecipients(this.draft.cc),
      bcc: validRecipients(this.draft.bcc),
      subject: this.draft.subject,
      body: this.editor?.getText() ?? "",
      html: this.editor?.getHTML() ?? "",
      inReplyTo: this.draft.inReplyTo,
      references: [...this.draft.references],
      attachments: this.files.map((f) => ({ path: f.path })),
      forwardAttachments: forward && this.forwarded.length
        ? { message: forward.ref, indexes: this.forwarded.map((f) => f.index) }
        : undefined,
    };
  }

  /**
   * Once saved, every attachment lives in the server draft: the chips are read
   * back from it (the same mechanism as forwarded attachments) and later saves
   * copy them from there. Files added meanwhile are kept as files.
   */
  private async adoptDraftAttachments(saved: DraftRef, savedPaths: string[]) {
    const detail = await api.getDraft(saved);
    const attachments = detail.message.attachments;
    this.draft.forward = attachments.length
      ? { ref: refOf(detail.message), attachments: [] }
      : null;
    this.forwarded = attachments.map((a) => ({ index: a.index, filename: a.filename, size: a.size }));
    this.files = this.files.filter((f) => !savedPaths.includes(f.path));
    this.attachmentsStale = false;
  }

  async saveDraft() {
    if (this.finished || !this.editor || !this.editorReady) return;
    if (this.imagesBlocked) {
      const reason = t("compose.draft.imagesBlocked");
      this.draftStatus = "error";
      this.draftError = reason;
      throw new Error(reason);
    }
    const current = this.binding.forAccount(this.draft.accountId);
    if (this.attachmentsStale && current) {
      try {
        await this.adoptDraftAttachments(current, this.files.map((f) => f.path));
      } catch (e) {
        this.draftStatus = "error";
        this.draftError = userMessage(e);
        throw e;
      }
    }
    const key = this.stateKey();
    if (key === this.savedKey) return;
    const message = this.outgoing();
    const savedPaths = this.files.map((f) => f.path);
    const hadAttachments = savedPaths.length > 0 || this.forwarded.length > 0;
    const previous = this.binding.forAccount(this.draft.accountId);
    const epoch = this.binding.epoch;
    this.draftStatus = "saving";
    try {
      // The backend appends first and removes the previous draft only afterwards.
      const saved = await mail.withRole(message.accountId, () => api.saveDraft(message, previous));
      if (epoch !== this.binding.epoch) {
        // The sender changed meanwhile: that draft stays with its own account
        // and this composer starts over for the new one.
        this.notifyDraftsChanged(message.accountId);
        return;
      }
      this.binding.adopt(saved.draft, epoch);
      this.syncDraft();
      this.savedKey = key;
      this.draftStatus = "saved";
      this.draftError = "";
      if (previous !== null && saved.draft !== null && !saved.previousRemoved && !this.oldCopyNoted) {
        this.oldCopyNoted = true;
        toasts.info(t("compose.draft.noUidplusKept"));
      }
      this.notifyDraftsChanged(this.draft.accountId);
      if (hadAttachments && saved.draft !== null) {
        this.attachmentsStale = true;
        await this.adoptDraftAttachments(saved.draft, savedPaths);
      }
      // Edits (or a change that reverted to an older text) made during the save.
      if (this.stateKey() !== this.savedKey) this.autosave.touch();
    } catch (e) {
      this.draftStatus = "error";
      this.draftError = userMessage(e);
      throw e;
    }
  }

  private notifyDraftsChanged(accountId: string) {
    if (this.windowMode) this.options?.onDraftsChanged?.(accountId);
    else void mail.draftsChanged(accountId);
  }

  private syncDraft() {
    const current = this.binding.forAccount(this.draft.accountId);
    this.hasDraft = current !== null;
    this.options?.onDraftRefChanged?.(current);
  }

  private close() {
    this.finished = true;
    if (this.options?.onClose) this.options.onClose();
    else mail.closeCompose();
  }

  /** Closing keeps the work: the draft is saved to the server first. */
  async requestClose() {
    // A sent message is no longer this composer's: its send goes on without it, and only Undo cancels it.
    if (this.finished) return;
    if (this.closePromise) {
      await this.closePromise;
      return;
    }
    if (this.closing || this.confirm !== null || this.confirmRetry || this.confirmAttachment || mail.ui.specialDialog !== null) return;
    if (this.savedKey === null) {
      this.close();
      return;
    }
    this.closing = true;
    // Waits for any save in flight, then saves again if what is on screen differs from it.
    const run = (async () => {
      const ok = await saveBeforeClose(this.autosave, () => this.stateKey(), () => this.savedKey);
      this.closing = false;
      if (ok) this.close();
      else this.confirm = "unsaved";
    })();
    this.closePromise = run;
    try {
      await run;
    } finally {
      this.closePromise = null;
    }
  }

  /** Closes after the user chose to drop the edits that could not be saved. */
  discardUnsaved() {
    this.confirm = null;
    this.autosave.stop();
    this.close();
  }

  async discard() {
    this.confirm = null;
    this.autosave.stop();
    await this.autosave.settle();
    const accountId = this.draft.accountId;
    try {
      // Only this account's own draft is ever deleted.
      const outcome = await discardDraft(this.binding, accountId, (saved) => api.deleteDraft(saved));
      if (outcome === "kept") {
        toasts.info(t("compose.draft.discardKept"));
      }
      if (outcome !== "none") this.notifyDraftsChanged(accountId);
    } catch (e) {
      this.error = t("compose.draft.deleteFailed", { reason: userMessage(e) });
      this.autosave.start();
      return;
    }
    this.close();
  }

  async showImages() {
    const current = this.binding.forAccount(this.draft.accountId);
    if (!current || !this.editor || this.imagesBusy || this.stateKey() !== this.savedKey) return;
    this.imagesBusy = true;
    this.error = null;
    try {
      const detail = await api.getDraft(current, true);
      this.editor.commands.setContent(detail.message.html);
      this.editorHtml = this.editor.getHTML();
      this.savedKey = this.stateKey();
      this.imagesBlocked = false;
    } catch (e) {
      this.error = userMessage(e);
    } finally {
      this.imagesBusy = false;
    }
  }

  removeImages() {
    this.imagesBlocked = false;
    if (this.savedKey !== null && this.stateKey() !== this.savedKey) this.autosave.touch();
  }

  private addFiles(picked: AttachmentFile[]) {
    const known = this.files.map((f) => f.path);
    this.files.push(...picked.filter((f) => !known.includes(f.path)));
  }

  // Attachment changes wait for a save in flight, which re-reads the chips.
  async removeForwarded(index: number) {
    await this.autosave.settle();
    this.forwarded = this.forwarded.filter((f) => f.index !== index);
  }

  async removeFile(path: string) {
    await this.autosave.settle();
    this.files = this.files.filter((f) => f.path !== path);
  }

  async attach() {
    this.error = null;
    try {
      const picked = await api.pickAttachments();
      await this.autosave.settle();
      this.addFiles(picked);
    } catch (e) {
      this.error = userMessage(e);
    }
  }

  async addDropped(paths: string[]) {
    this.error = null;
    try {
      const described = await api.describeAttachments(paths);
      await this.autosave.settle();
      this.addFiles(described);
    } catch (e) {
      this.error = userMessage(e);
    }
  }

  /** The user chose to send again after a delivery that may have succeeded. */
  retrySend() {
    this.confirmRetry = false;
    void this.send(true);
  }

  /** The user chose to send anyway after the forgotten-attachment warning. */
  sendWithoutAttachment() {
    this.confirmAttachment = false;
    void this.send(this.uncertain, true);
  }

  /** The user chose to add an attachment from the forgotten-attachment warning. */
  attachFromPrompt() {
    this.confirmAttachment = false;
    void this.attach();
  }

  /**
   * Send: the composer closes at once. Validation failures stay in the composer. The rest is handed to pending-send.ts,
   * which owns the send from here (the wait for a save in flight, the undo window, delivery) and needs only this snapshot.
   */
  async send(retryConfirmed = false, skipAttachmentCheck = false) {
    if (this.finished || this.closing) return;
    const claimed = this.binding.forAccount(this.draft.accountId);
    if (claimed && isSendPending(claimed)) {
      this.error = t("send.pending");
      return;
    }
    if (this.uncertain && !retryConfirmed) {
      this.confirmRetry = true;
      return;
    }
    this.error = null;
    const to = parseAddressList(this.draft.to);
    const cc = parseAddressList(this.draft.cc);
    const bcc = parseAddressList(this.draft.bcc);
    if (!to.length && !cc.length && !bcc.length) {
      this.error = t("compose.error.recipientRequired");
      this.toEl?.focus();
      return;
    }
    const invalid = [...invalidRecipients(this.draft.to), ...invalidRecipients(this.draft.cc), ...invalidRecipients(this.draft.bcc)];
    if (invalid.length) {
      this.error = tp("compose.error.invalidAddresses", invalid.length, { addresses: invalid.join(", ") });
      return;
    }
    if (!to.length) {
      this.error = t("compose.error.toRequired");
      this.toEl?.focus();
      return;
    }
    const editor = this.editor;
    if (!editor) return;
    if (this.overLimit) {
      this.error = t("compose.error.attachmentsOverLimit", { size: formatSize(this.attachmentBytes) });
      return;
    }
    // An earlier save could not read its attachments back: they cannot be sent from the draft yet. Nothing is
    // sent from here; the read-back is retried in the background and the composer stays open with the error.
    if (this.attachmentsStale) {
      this.error = t("compose.error.attachmentsReadback");
      this.autosave.touch();
      return;
    }
    if (
      !skipAttachmentCheck &&
      detectForgottenAttachment({
        html: editor.getHTML(),
        text: editor.getText(),
        attachmentCount: this.files.length + this.forwarded.length,
        enabled: loadForgottenAttachmentCheck(),
      }) !== null
    ) {
      this.confirmAttachment = true;
      return;
    }
    if (this.windowMode && this.options?.onHandoffSend) {
      this.closing = true;
      let source: SendSource;
      try {
        source = await this.settleSource();
      } catch (e) {
        this.closing = false;
        this.error = userMessage(e);
        return;
      }
      if (source.stale) {
        this.closing = false;
        this.error = t("compose.error.attachmentsReadback");
        this.autosave.touch();
        return;
      }
      try {
        await this.options.onHandoffSend({
          handoffId: createHandoffId(),
          draft: { ...($state.snapshot(this.draft) as ComposeDraft), resume: null },
          recipients: { to, cc, bcc },
          body: { html: editor.getHTML(), text: editor.getText() },
          identityId: this.identityState.selectedId || null,
          saved: source.saved,
          source,
          restore: {
            signatureId: this.signatureId,
            signatureTouched: this.signatureTouched,
            showCcBcc: this.showCcBcc || this.showCc || this.showBcc,
          },
        });
      } catch (e) {
        this.closing = false;
        this.error = userMessage(e);
        return;
      }
      this.autosave.stop();
      this.close();
      return;
    }
    const handle = startPendingSend({
      draft: { ...($state.snapshot(this.draft) as ComposeDraft), resume: null },
      recipients: { to, cc, bcc },
      body: { html: editor.getHTML(), text: editor.getText() },
      identityId: this.identityState.selectedId || null,
      saved: this.binding.forAccount(this.draft.accountId),
      files: $state.snapshot(this.files) as AttachmentFile[],
      forwarded: $state.snapshot(this.forwarded) as ForwardChip[],
      source: this.settleSource(),
      restore: {
        signatureId: this.signatureId,
        signatureTouched: this.signatureTouched,
        showCcBcc: this.showCcBcc || this.showCc || this.showBcc,
      },
      inline: this.inline,
      hostRef: this.hostRef,
    });
    if (!handle) {
      toasts.error(t("send.pending"));
      return;
    }
    // No new save starts after Send: an edit waiting for its autosave is part of the snapshot instead.
    // A save already in flight is settled by the send (see settleSource).
    this.autosave.stop();
    this.close();
  }

  /** Waits for the composer's last save, if one is in flight, then reads the draft and its attachments as they now stand. */
  private async settleSource(): Promise<SendSource> {
    await this.autosave.settle();
    return {
      saved: this.binding.forAccount(this.draft.accountId),
      forward: $state.snapshot(this.draft.forward) as ComposeDraft["forward"],
      files: $state.snapshot(this.files) as AttachmentFile[],
      forwarded: $state.snapshot(this.forwarded) as ForwardChip[],
      stale: this.attachmentsStale,
    };
  }

  /** Keys of the composer: Ctrl/Cmd+Enter sends, plain Enter in a field never does; inline or window mode, Escape closes. */
  handleKeydown(event: KeyboardEvent) {
    // The modal handles Escape itself; inline and window mode handle it on the form.
    // ProseMirror always marks Escape as handled, without doing anything with it, so in the body that flag is ignored.
    const inBody = event.target instanceof Element && event.target.closest(".ProseMirror") !== null;
    if ((this.inline || this.windowMode) && event.key === "Escape" && !event.isComposing && (inBody || !event.defaultPrevented)) {
      event.preventDefault();
      event.stopPropagation();
      void this.requestClose();
      return;
    }
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void this.send();
      return;
    }
    // Plain Enter in To, Cc, Bcc or Subject would submit the form, sending a message that may still be empty.
    if (event.key === "Enter" && event.target instanceof HTMLInputElement) event.preventDefault();
  }
}
