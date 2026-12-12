// The compose state and behaviour shared by the modal composer and the inline reply: recipients,
// subject, sender and signature, the editor and its server draft, attachments, the send with its
// undo window, and closing. The two shells only lay it out.
import type { Editor } from "@tiptap/core";
import { untrack } from "svelte";
import { api, isTauri } from "#lib/api";
import { userMessage } from "#lib/errors";
import { applySignature, composeHtml } from "#lib/editor/extensions";
import { signatureKindFor } from "#lib/signatures";
import { emptyDraft, formatSize, invalidRecipients, parseAddressList, type ComposeDraft, type ForwardChip } from "#lib/format";
import { mail } from "#lib/store.svelte";
import { preparePendingSend, startPendingSend, type PendingSend } from "#lib/pending-send";
import { isSendPending, SEND_PENDING_EN, SEND_PENDING_ES } from "#lib/pending-registry";
import { putHandoff, takeHandoff, type ComposeHandoff } from "#lib/compose-handoff";
import { parseSender, senderOptions, senderValue, showSender } from "#lib/compose-sender";
import { AUTOSAVE_DELAY_MS, createAutosave, createDraftBinding, discardDraft, saveBeforeClose, validRecipients } from "#lib/drafts";
import { toasts } from "#lib/toast.svelte";
import { tr } from "#lib/locale.svelte";
import { IdentitySelection, type IdentitySelectionState } from "#lib/identity-selection";
import { refOf, type AttachmentFile, type DraftRef, type MessageRef, type OutgoingMessage } from "#lib/types";

/** Same limit the backend enforces on the attachments of one message. */
const MAX_ATTACHMENT_BYTES = 25 * 1024 * 1024;

function uncertainWarning(): string {
  return tr("Delivery may have succeeded. Check Sent before retrying.", "Es posible que el envío se haya completado. Revisa Enviados antes de volver a intentarlo.");
}

/**
 * One composer's work. `inline` is the reply written in the reader; otherwise it is the modal.
 * While an inline reply is open the modal stays idle (`active` is false) and the reader's composer does the work.
 * Shells read the state, bind the inputs and call the methods; they hold no compose logic of their own.
 */
export class ComposeController {
  readonly inline: boolean;
  readonly active: boolean;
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
  sending = $state(false);
  pending = $state(false);
  preparing = $state(false);
  uncertain = $state(false);
  confirmRetry = $state(false);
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
  private attachmentsStale = false;
  private oldCopyNoted = false;
  /** Closed for good, or moved to the modal composer: nothing may touch the compose state any more. */
  private finished = false;
  /** Set once the message was sent: nothing may recreate its draft. */
  private done = false;
  private gone = false;
  /** The send waiting out its undo window; it outlives the shell (see pending-send.ts). */
  private pendingSend: PendingSend | null = null;
  /** Body captured when Send was pressed: the editor may be destroyed while the pre-send save is in flight. */
  private frozen: { html: string; text: string } | null = null;
  private readonly autosave: ReturnType<typeof createAutosave>;

  readonly senders = $derived(senderOptions(mail.accounts.items, this.draft.accountId, this.identityState.identities, this.draft.mode === "new"));
  readonly senderShown = $derived(showSender(mail.accounts.items, this.identityState.identities));
  readonly senderKey = $derived(senderValue(this.draft.accountId, this.identityState.selectedId));
  readonly titles = $derived({ new: tr("New message", "Nuevo mensaje"), reply: tr("Reply", "Responder"), replyAll: tr("Reply all", "Responder a todos"), forward: tr("Forward", "Reenviar") });
  readonly attachmentBytes = $derived(
    this.files.reduce((sum, f) => sum + f.size, 0) + this.forwarded.reduce((sum, f) => sum + f.size, 0),
  );
  readonly overLimit = $derived(this.attachmentBytes > MAX_ATTACHMENT_BYTES);

  constructor(initial: ComposeDraft, inline: boolean) {
    this.inline = inline;
    this.active = untrack(() => inline || !mail.composer.inline);
    this.handoff = untrack(() => (this.active ? takeHandoff() : null));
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
        if (this.savedKey !== null && key !== this.savedKey && !this.sending && !this.closing) this.autosave.touch();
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
      this.initialContent = handoff ? handoff.html : start.resume ? start.resume.html : composeHtml(signature, start.quote);
      this.editorReady = true;
    });

    // Files dropped on the window arrive as paths (best effort; Tauri only).
    let unlisten: (() => void) | undefined;
    if (isTauri) {
      void import("@tauri-apps/api/webview").then(async ({ getCurrentWebview }) => {
        const off = await getCurrentWebview().onDragDropEvent((event) => {
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") this.dragging = !this.sending;
          else if (payload.type === "leave") this.dragging = false;
          else if (payload.type === "drop") {
            this.dragging = false;
            if (!this.sending) void this.addDropped(payload.paths);
          }
        });
        if (alive) unlisten = off;
        else off();
      });
    }
    return () => {
      alive = false;
      if (this.inline) {
        mail.composer.setInlineCloser(null);
        // The reader went away (message deleted, folder changed): keep the work in the server draft.
        if (!this.finished && !this.done && !this.sending) void this.autosave.flush().catch(() => {});
      }
      this.autosave.stop();
      this.gone = true;
      this.pendingSend?.detach();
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

  /** Moves this inline reply to the modal composer, keeping everything typed so far. */
  async popOut() {
    if (!this.inline || !this.editor || this.sending || this.pending || this.closing || this.finished || this.confirm) return;
    this.autosave.stop();
    await this.autosave.settle();
    const snapshot = $state.snapshot(this.draft) as ComposeDraft;
    putHandoff({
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
    });
    this.finished = true;
    mail.popOutCompose({ ...snapshot, resume: null });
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
      body: this.frozen?.text ?? this.editor?.getText() ?? "",
      html: this.frozen?.html ?? this.editor?.getHTML() ?? "",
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
    if (this.done || !this.editor || !this.editorReady) return;
    if (this.imagesBlocked) {
      const reason = tr(
        "Remote images in this draft are hidden. Show them or remove them to save.",
        "Las imágenes remotas de este borrador están ocultas. Muéstralas o quítalas para guardar.",
      );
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
        void mail.draftsChanged(message.accountId);
        return;
      }
      this.binding.adopt(saved.draft, epoch);
      this.syncDraft();
      this.savedKey = key;
      this.draftStatus = "saved";
      this.draftError = "";
      if (previous !== null && saved.draft !== null && !saved.previousRemoved && !this.oldCopyNoted) {
        this.oldCopyNoted = true;
        toasts.info(tr(
          "This server does not support UIDPLUS, so earlier copies of the draft are kept in Drafts.",
          "Este servidor no admite UIDPLUS, así que las copias anteriores del borrador se conservan en Borradores.",
        ));
      }
      void mail.draftsChanged(this.draft.accountId);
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

  private syncDraft() {
    this.hasDraft = this.binding.forAccount(this.draft.accountId) !== null;
  }

  private close() {
    this.finished = true;
    mail.closeCompose();
  }

  /** Closing keeps the work: the draft is saved to the server first. */
  async requestClose() {
    if (this.pending) {
      // Closing never cancels a send; only Undo does. The send carries on without this composer.
      this.close();
      return;
    }
    if (this.sending || this.closing) return;
    if (this.savedKey === null) {
      this.close();
      return;
    }
    this.closing = true;
    // Waits for any save in flight, then saves again if what is on screen differs from it.
    const ok = await saveBeforeClose(this.autosave, () => this.stateKey(), () => this.savedKey);
    this.closing = false;
    if (ok) this.close();
    else this.confirm = "unsaved";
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
        toasts.info(tr(
          "The saved draft was kept in Drafts: the server lacks UIDPLUS or the folder changed.",
          "El borrador guardado se conservó en Borradores: el servidor no admite UIDPLUS o la carpeta cambió.",
        ));
      }
      if (outcome !== "none") void mail.draftsChanged(accountId);
    } catch (e) {
      this.error = tr(`Could not delete the draft: ${userMessage(e)}`, `No se pudo eliminar el borrador: ${userMessage(e)}`);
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

  /** Undo: the only way to cancel a send once it is waiting out its window. */
  cancelSend() {
    this.pendingSend?.cancel();
  }

  async send(retryConfirmed = false) {
    if (this.sending) return;
    const claimed = this.binding.forAccount(this.draft.accountId);
    if (claimed && isSendPending(claimed)) {
      this.error = tr(SEND_PENDING_EN, SEND_PENDING_ES);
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
      this.error = tr("Add at least one recipient.", "Agrega al menos un destinatario.");
      this.toEl?.focus();
      return;
    }
    const invalid = [...invalidRecipients(this.draft.to), ...invalidRecipients(this.draft.cc), ...invalidRecipients(this.draft.bcc)];
    if (invalid.length) {
      this.error = `${invalid.length === 1 ? tr("Check this address", "Revisa esta dirección") : tr("Check these addresses", "Revisa estas direcciones")}: ${invalid.join(", ")}`;
      return;
    }
    if (!to.length) {
      this.error = tr("Add at least one recipient in To.", "Agrega al menos un destinatario en Para.");
      this.toEl?.focus();
      return;
    }
    const editor = this.editor;
    if (!editor) return;
    if (this.overLimit) {
      this.error = tr(`Attachments total ${formatSize(this.attachmentBytes)}; the limit is 25 MB.`, `Los archivos adjuntos suman ${formatSize(this.attachmentBytes)}; el límite es 25 MB.`);
      return;
    }
    // Sequential: freeze what was pressed, let the last edits reach Drafts through the normal save path
    // (which rebinds the draft reference and the attachment sources), then snapshot and claim in one step.
    // The wait is bounded by the backend, not here; a failed save never blocks the send, which then goes from memory.
    // This keeps running after an unmount: the closure owns the state.
    const preparation = preparePendingSend();
    if (!preparation) return;
    const html = editor.getHTML();
    const text = editor.getText();
    this.frozen = { html, text };
    this.sending = true;
    this.preparing = true;
    this.autosave.stop();
    try {
      await this.autosave.settle();
      if (this.savedKey !== null && (this.stateKey() !== this.savedKey || this.attachmentsStale)) await this.saveDraft().catch(() => {});
    } catch (e) {
      preparation.complete(null);
      this.sending = false;
      this.error = userMessage(e);
      this.autosave.start();
      return;
    } finally {
      this.preparing = false;
      this.frozen = null;
    }
    // A failed readback after the save leaves a stale attachment source: nothing is claimed or sent.
    if (this.attachmentsStale) {
      preparation.complete(null);
      this.sending = false;
      this.error = tr(
        "Could not read the attachments back from the saved draft. The message was not sent.",
        "No se pudieron leer los adjuntos del borrador guardado. El mensaje no se envió.",
      );
      toasts.error(this.error);
      this.autosave.start();
      return;
    }
    // From here to the outcome nothing saves or replaces the draft.
    const forward = this.draft.forward;
    const snapshot = { ...($state.snapshot(this.draft) as ComposeDraft), resume: null };
    const content = {
      html,
      text,
      attachments: this.files.map((f) => ({ path: f.path })),
      forward: forward && this.forwarded.length
        ? { message: forward.ref, indexes: this.forwarded.map((f) => f.index) }
        : null,
    };
    this.pending = true;
    const handle = startPendingSend({
      draft: snapshot,
      recipients: { to, cc, bcc },
      content,
      identityId: this.identityState.selectedId || null,
      saved: this.binding.forAccount(snapshot.accountId),
      restore: {
        files: $state.snapshot(this.files) as AttachmentFile[],
        forwarded: $state.snapshot(this.forwarded) as ForwardChip[],
        signatureId: this.signatureId,
        signatureTouched: this.signatureTouched,
        showCcBcc: this.showCcBcc || this.showCc || this.showBcc,
      },
      inline: this.inline,
      hostRef: this.hostRef,
    }, () => { if (!this.gone) this.pending = false; }, true);
    preparation.complete(handle);
    if (!handle) {
      this.pending = false;
      this.sending = false;
      toasts.error(tr(SEND_PENDING_EN, SEND_PENDING_ES));
      this.autosave.start();
      return;
    }
    this.pendingSend = handle;
    if (this.gone) handle.detach();
    try {
      // The backend removes the server draft once the message has been accepted.
      const result = await handle.result;
      if (!this.gone && result === "sent") {
        this.done = true;
        this.close();
      }
    } catch (e) {
      if (!this.gone) {
        this.uncertain = true;
        this.error = `${uncertainWarning()} ${userMessage(e)}`;
      }
    } finally {
      this.pendingSend = null;
      if (!this.gone) {
        this.pending = false;
        this.sending = false;
        if (!this.done) {
          this.autosave.start();
          if (this.savedKey !== null && this.stateKey() !== this.savedKey) this.autosave.touch();
        }
      }
    }
  }

  /** Keys of the composer: Ctrl/Cmd+Enter sends; inline, Escape closes the reply. */
  handleKeydown(event: KeyboardEvent) {
    // The modal handles Escape itself; inline, the form does.
    if (this.inline && event.key === "Escape" && !event.defaultPrevented) {
      event.preventDefault();
      event.stopPropagation();
      void this.requestClose();
      return;
    }
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void this.send();
    }
  }
}
