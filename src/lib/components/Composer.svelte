<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import type { Editor } from "@tiptap/core";
  import { api, isTauri } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { applySignature, composeHtml } from "#lib/editor/extensions";
  import { signatureKindFor } from "#lib/signatures";
  import { addressLabel, formatFullDate, formatSize, invalidRecipients, parseAddressList, type ComposeDraft, type ForwardChip } from "#lib/format";
  import { mail } from "#lib/store.svelte";
  import { preparePendingSend, QUIT_WAIT_EN, QUIT_WAIT_ES, startPendingSend, type PendingSend } from "#lib/pending-send";
  import { isSendPending, SEND_PENDING_EN, SEND_PENDING_ES } from "#lib/pending-registry";
  import { putHandoff, takeHandoff } from "#lib/compose-handoff";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { parseSender, senderOptions, senderValue, showSender } from "#lib/compose-sender";
  import { AUTOSAVE_DELAY_MS, createAutosave, createDraftBinding, discardDraft, saveBeforeClose, validRecipients } from "#lib/drafts";
  import { toasts } from "#lib/toast.svelte";
  import { IdentitySelection, type IdentitySelectionState } from "#lib/identity-selection";
  import { refOf, type AttachmentFile, type DraftRef, type OutgoingMessage } from "#lib/types";
  import { onMount, untrack } from "svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import MessageFrame from "./MessageFrame.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Modal from "./Modal.svelte";
  import RecipientChips from "./RecipientChips.svelte";
  import RichTextEditor from "./RichTextEditor.svelte";
  import RecipientInput from "./RecipientInput.svelte";

  /** Same limit the backend enforces on the attachments of one message. */
  const MAX_ATTACHMENT_BYTES = 25 * 1024 * 1024;

  const uid = $props.id();
  let { draft: initial, inline = false, cmdTarget = null }: { draft: ComposeDraft; inline?: boolean; cmdTarget?: HTMLElement | null } = $props();

  // The page mounts one composer for every draft; while the reply is inline in the
  // reader, that one stays idle and the reader's own (inline) composer does the work.
  const active = untrack(() => inline || !mail.composer.inline);
  // A reply moved out of the inline composer arrives with its work in progress.
  const handoff = untrack(() => (active && !inline ? takeHandoff() : null));

  // Local editable copy; the initial snapshot decides "dirty".
  const start = untrack(() => $state.snapshot(initial)) as ComposeDraft;
  let draft = $state<ComposeDraft>({ ...start, references: [...start.references] });
  let showCcBcc = $state(handoff?.showCcBcc ?? !!(start.cc || start.bcc));
  // Inline replies show Cc and Bcc as separate rows, each only when used or asked for.
  let showCc = $state(!!start.cc || (handoff?.showCcBcc ?? false));
  let showBcc = $state(!!start.bcc || (handoff?.showCcBcc ?? false));
  let showFormat = $state(false);
  let showOriginal = $state(false);
  let menu = $state<{ x: number; y: number; label: string; items: MenuItem[] } | null>(null);
  let sending = $state(false);
  let pending = $state(false);
  let uncertain = $state(handoff?.uncertain ?? false);
  let confirmRetry = $state(false);
  /** The send waiting out its undo window; it outlives this component (see pending-send.ts). */
  let pendingSend: PendingSend | null = null;
  let gone = false;
  let preparing = $state(false);
  /** Body captured when Send was pressed: the editor may be destroyed while the pre-send save is in flight. */
  let frozen: { html: string; text: string } | null = null;
  const uncertainWarning = () => tr("Delivery may have succeeded. Check Sent before retrying.", "Es posible que el envío se haya completado. Revisa Enviados antes de volver a intentarlo.");
  let error = $state<string | null>(handoff?.uncertain ? uncertainWarning() : null);
  let toEl = $state<HTMLInputElement>();
  let identityState = $state<IdentitySelectionState>({ accountId: "", selectedId: "", identities: [], error: null, loading: false });
  const identities = new IdentitySelection(api.listIdentities, (state) => { identityState = state; });

  // Rich-text body. The editor is created once the saved signatures are known,
  // so the default signature is part of its first content.
  let editor: Editor | undefined;
  let editorReady = $state(false);
  let initialContent = $state("");
  let initialHtml = "";
  let editorHtml = $state("");
  let signatureId = $state(handoff?.signatureId ?? "");
  let signatureTouched = handoff?.signatureTouched ?? false;

  // Attachments: files from disk, and the original's attachments when forwarding.
  let files = $state<AttachmentFile[]>(handoff ? handoff.files.map((f) => ({ ...f })) : []);
  let forwarded = $state<ForwardChip[]>(handoff ? handoff.forwarded.map((a) => ({ ...a })) : start.forward ? start.forward.attachments.map((a) => ({ ...a })) : []);
  let dragging = $state(false);

  // Server draft: its UID in the Drafts folder, and what the last save contained.
  // It belongs to one account: switching the sender starts a new draft.
  const binding = createDraftBinding();
  if (handoff) {
    if (handoff.saved) binding.adopt(handoff.saved, binding.epoch);
  } else if (start.resume) binding.adopt(start.resume.draft, binding.epoch);
  let hasDraft = $state(binding.ref !== null);
  const syncDraft = () => (hasDraft = binding.forAccount(draft.accountId) !== null);
  // Remote images of a resumed draft stay blocked until approved; saving while
  // blocked would silently strip them from the draft, so it waits for a choice.
  let imagesBlocked = $state(handoff?.imagesBlocked ?? start.resume?.remoteImages === "blocked");
  let imagesBusy = $state(false);
  let draftStatus = $state<"idle" | "saving" | "saved" | "error">("idle");
  let draftError = $state("");
  let savedKey = $state<string | null>(null);
  let attachmentsStale = false;
  let closing = $state(false);
  let confirm = $state<"discard" | "unsaved" | null>(null);
  let oldCopyNoted = false;
  /** Closed for good, or moved to the modal composer: nothing may touch the compose state any more. */
  let finished = false;
  /** Set once the message was sent: nothing may recreate its draft. */
  let done = false;

  const senders = $derived(senderOptions(mail.accounts.items, draft.accountId, identityState.identities, draft.mode === "new"));
  const senderShown = $derived(showSender(mail.accounts.items, identityState.identities));

  function chooseSender(value: string) {
    const next = parseSender(value);
    if (next.accountId !== draft.accountId) chooseAccount(next.accountId);
    else identities.select(next.identityId);
  }

  const titles = $derived({ new: tr("New message", "Nuevo mensaje"), reply: tr("Reply", "Responder"), replyAll: tr("Reply all", "Responder a todos"), forward: tr("Forward", "Reenviar") });

  /** Everything that ends up in the draft; a different key means unsaved edits. */
  function stateKey(): string {
    return JSON.stringify([
      draft.accountId, draft.to, draft.cc, draft.bcc, draft.subject, editorHtml, identityState.selectedId,
      files.map((f) => f.path), forwarded.map((f) => f.index),
    ]);
  }

  const autosave = createAutosave(saveDraft, AUTOSAVE_DELAY_MS, () => {});

  // Edits schedule a debounced save to the server's Drafts folder.
  $effect(() => {
    const key = stateKey();
    untrack(() => {
      if (savedKey !== null && key !== savedKey && !sending && !closing) autosave.touch();
    });
  });

  const attachmentBytes = $derived(
    files.reduce((sum, f) => sum + f.size, 0) + forwarded.reduce((sum, f) => sum + f.size, 0),
  );
  const overLimit = $derived(attachmentBytes > MAX_ATTACHMENT_BYTES);

  onMount(() => {
    if (!active) return;
    let alive = true;
    if (inline) mail.composer.setInlineCloser(async () => {
      await requestClose();
      return finished;
    });
    void identities.switchAccount(start.accountId).then(() => {
      const wanted = handoff ? handoff.identityId : start.resume?.identityId;
      if (!alive || !wanted) return;
      // Restoring the draft's identity is not an edit.
      const unchanged = savedKey !== null && stateKey() === savedKey;
      identities.select(wanted);
      if (unchanged) savedKey = stateKey();
    });
    void mail.ensureSignatures().then(() => {
      if (!alive) return;
      // A resumed draft already contains its signature and quote.
      const carried = handoff !== null || !!start.resume;
      const signature = carried ? null : mail.defaultSignature(start.accountId, signatureKindFor(start.mode));
      if (!handoff) signatureId = signature?.id ?? "";
      initialContent = handoff ? handoff.html : start.resume ? start.resume.html : composeHtml(signature, start.quote);
      editorReady = true;
    });

    // Files dropped on the window arrive as paths (best effort; Tauri only).
    let unlisten: (() => void) | undefined;
    if (isTauri) {
      void import("@tauri-apps/api/webview").then(async ({ getCurrentWebview }) => {
        const off = await getCurrentWebview().onDragDropEvent((event) => {
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") dragging = !sending;
          else if (payload.type === "leave") dragging = false;
          else if (payload.type === "drop") {
            dragging = false;
            if (!sending) void addDropped(payload.paths);
          }
        });
        if (alive) unlisten = off;
        else off();
      });
    }
    return () => {
      alive = false;
      if (inline) {
        mail.composer.setInlineCloser(null);
        // The reader went away (message deleted, folder changed): keep the work in the server draft.
        if (!finished && !done && !sending) void autosave.flush().catch(() => {});
      }
      autosave.stop();
      gone = true;
      pendingSend?.detach();
      unlisten?.();
      // Never leave a composer registered that no longer has a screen.
      if (inline && !finished) mail.closeCompose();
    };
  });

  function editorReadyHandler(ed: Editor) {
    editor = ed;
    initialHtml = ed.getHTML();
    editorHtml = initialHtml;
    savedKey = handoff ? (handoff.savedKey ?? "") : stateKey();
    // Replies start in the body (before the quote); others in To.
    requestAnimationFrame(() => {
      if (ed.isDestroyed) return;
      if (handoff) ed.commands.focus("end");
      else if (start.mode === "reply" || start.mode === "replyAll") ed.commands.focus("start");
      else toEl?.focus();
    });
  }

  /** Moves a node into another element for as long as it lives (the reader's toolbar slot). */
  function portal(node: HTMLElement, target: HTMLElement) {
    target.appendChild(node);
    return { destroy: () => node.remove() };
  }

  function openMenu(event: MouseEvent, label: string, items: MenuItem[]) {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: rect.left, y: rect.bottom + 4, label, items };
  }

  // A row holding recipients is never hidden: they would be sent unseen.
  function toggleCc() {
    showCc = !showCc || !!draft.cc.trim();
  }
  function toggleBcc() {
    showBcc = !showBcc || !!draft.bcc.trim();
  }

  function signatureItems(): MenuItem[] {
    const none: MenuItem = { label: tr("No signature", "Sin firma"), icon: signatureId === "" ? "check" : undefined, run: () => chooseSignature("") };
    return [none, ...mail.prefs.signatures.map((s): MenuItem => ({ label: s.name, icon: signatureId === s.id ? "check" : undefined, run: () => chooseSignature(s.id) }))];
  }

  function moreItems(): MenuItem[] {
    return [
      { label: tr("Open in window", "Abrir en ventana"), icon: "compose", run: () => void popOut() },
      { label: showCc ? tr("Hide Cc", "Ocultar Cc") : tr("Show Cc", "Mostrar Cc"), run: toggleCc },
      { label: showBcc ? tr("Hide Bcc", "Ocultar Cco") : tr("Show Bcc", "Mostrar Cco"), run: toggleBcc },
    ];
  }

  /** Plain-text excerpt of the original message, for the collapsed view. */
  const original = $derived.by(() => {
    const detail = mail.reader.detail;
    if (!inline || !detail) return null;
    let text = detail.text?.trim() ?? "";
    if (!text && detail.html.trim()) text = (new DOMParser().parseFromString(detail.html, "text/html").body.textContent ?? "").trim();
    return {
      sender: addressLabel(detail.from[0]) || tr("(unknown sender)", "(remitente desconocido)"),
      date: formatFullDate(detail.date),
      subject: detail.subject,
      html: detail.html.trim() ? detail.html : "",
      text,
    };
  });

  function close() {
    finished = true;
    mail.closeCompose();
  }

  /** Moves this inline reply to the modal composer, keeping everything typed so far. */
  async function popOut() {
    if (!inline || !editor || sending || pending || closing || finished || confirm) return;
    autosave.stop();
    await autosave.settle();
    const snapshot = $state.snapshot(draft) as ComposeDraft;
    putHandoff({
      html: editor.getHTML(),
      identityId: identityState.selectedId || null,
      signatureId,
      signatureTouched,
      files: $state.snapshot(files) as AttachmentFile[],
      forwarded: $state.snapshot(forwarded) as ForwardChip[],
      saved: binding.forAccount(draft.accountId),
      savedKey,
      showCcBcc: showCcBcc || showCc || showBcc,
      imagesBlocked,
      ...(uncertain ? { uncertain } : {}),
    });
    finished = true;
    mail.popOutCompose({ ...snapshot, resume: null });
  }

  function outgoing(): OutgoingMessage {
    const forward = draft.forward;
    return {
      accountId: draft.accountId,
      identityId: identityState.selectedId || null,
      to: validRecipients(draft.to),
      cc: validRecipients(draft.cc),
      bcc: validRecipients(draft.bcc),
      subject: draft.subject,
      body: frozen?.text ?? editor?.getText() ?? "",
      html: frozen?.html ?? editor?.getHTML() ?? "",
      inReplyTo: draft.inReplyTo,
      references: [...draft.references],
      attachments: files.map((f) => ({ path: f.path })),
      forwardAttachments: forward && forwarded.length
        ? { message: forward.ref, indexes: forwarded.map((f) => f.index) }
        : undefined,
    };
  }

  /**
   * Once saved, every attachment lives in the server draft: the chips are read
   * back from it (the same mechanism as forwarded attachments) and later saves
   * copy them from there. Files added meanwhile are kept as files.
   */
  async function adoptDraftAttachments(saved: DraftRef, savedPaths: Set<string>) {
    const detail = await api.getDraft(saved);
    const attachments = detail.message.attachments;
    draft.forward = attachments.length
      ? { ref: refOf(detail.message), attachments: [] }
      : null;
    forwarded = attachments.map((a) => ({ index: a.index, filename: a.filename, size: a.size }));
    files = files.filter((f) => !savedPaths.has(f.path));
    attachmentsStale = false;
  }

  async function saveDraft() {
    if (done || !editor || !editorReady) return;
    if (imagesBlocked) {
      const reason = tr(
        "Remote images in this draft are hidden. Show them or remove them to save.",
        "Las imágenes remotas de este borrador están ocultas. Muéstralas o quítalas para guardar.",
      );
      draftStatus = "error";
      draftError = reason;
      throw new Error(reason);
    }
    const current = binding.forAccount(draft.accountId);
    if (attachmentsStale && current) {
      try {
        await adoptDraftAttachments(current, new Set(files.map((f) => f.path)));
      } catch (e) {
        draftStatus = "error";
        draftError = userMessage(e);
        throw e;
      }
    }
    const key = stateKey();
    if (key === savedKey) return;
    const message = outgoing();
    const savedPaths = new Set(files.map((f) => f.path));
    const hadAttachments = savedPaths.size > 0 || forwarded.length > 0;
    const previous = binding.forAccount(draft.accountId);
    const epoch = binding.epoch;
    draftStatus = "saving";
    try {
      // The backend appends first and removes the previous draft only afterwards.
      const saved = await mail.withRole(message.accountId, () => api.saveDraft(message, previous));
      if (epoch !== binding.epoch) {
        // The sender changed meanwhile: that draft stays with its own account
        // and this composer starts over for the new one.
        void mail.draftsChanged(message.accountId);
        return;
      }
      binding.adopt(saved.draft, epoch);
      syncDraft();
      savedKey = key;
      draftStatus = "saved";
      draftError = "";
      if (previous !== null && saved.draft !== null && !saved.previousRemoved && !oldCopyNoted) {
        oldCopyNoted = true;
        toasts.info(tr(
          "This server does not support UIDPLUS, so earlier copies of the draft are kept in Drafts.",
          "Este servidor no admite UIDPLUS, así que las copias anteriores del borrador se conservan en Borradores.",
        ));
      }
      void mail.draftsChanged(draft.accountId);
      if (hadAttachments && saved.draft !== null) {
        attachmentsStale = true;
        await adoptDraftAttachments(saved.draft, savedPaths);
      }
      // Edits (or a change that reverted to an older text) made during the save.
      if (stateKey() !== savedKey) autosave.touch();
    } catch (e) {
      draftStatus = "error";
      draftError = userMessage(e);
      throw e;
    }
  }

  /** Closing keeps the work: the draft is saved to the server first. */
  async function requestClose() {
    if (pending) {
      // Closing never cancels a send; only Undo does. The send carries on without this composer.
      close();
      return;
    }
    if (sending || closing) return;
    if (savedKey === null) {
      close();
      return;
    }
    closing = true;
    // Waits for any save in flight, then saves again if what is on screen differs from it.
    const ok = await saveBeforeClose(autosave, stateKey, () => savedKey);
    closing = false;
    if (ok) close();
    else confirm = "unsaved";
  }

  async function discard() {
    confirm = null;
    autosave.stop();
    await autosave.settle();
    const accountId = draft.accountId;
    try {
      // Only this account's own draft is ever deleted.
      const outcome = await discardDraft(binding, accountId, (saved) => api.deleteDraft(saved));
      if (outcome === "kept") {
        toasts.info(tr(
          "The saved draft was kept in Drafts: the server lacks UIDPLUS or the folder changed.",
          "El borrador guardado se conservó en Borradores: el servidor no admite UIDPLUS o la carpeta cambió.",
        ));
      }
      if (outcome !== "none") void mail.draftsChanged(accountId);
    } catch (e) {
      error = tr(`Could not delete the draft: ${userMessage(e)}`, `No se pudo eliminar el borrador: ${userMessage(e)}`);
      autosave.start();
      return;
    }
    close();
  }

  async function showImages() {
    const current = binding.forAccount(draft.accountId);
    if (!current || !editor || imagesBusy || stateKey() !== savedKey) return;
    imagesBusy = true;
    error = null;
    try {
      const detail = await api.getDraft(current, true);
      editor.commands.setContent(detail.message.html);
      editorHtml = editor.getHTML();
      savedKey = stateKey();
      imagesBlocked = false;
    } catch (e) {
      error = userMessage(e);
    } finally {
      imagesBusy = false;
    }
  }

  function removeImages() {
    imagesBlocked = false;
    if (savedKey !== null && stateKey() !== savedKey) autosave.touch();
  }

  function chooseSignature(id: string) {
    signatureId = id;
    signatureTouched = true;
    if (editor) applySignature(editor, mail.prefs.signatures.find((s) => s.id === id) ?? null);
  }

  function chooseAccount(accountId: string) {
    // A saved draft stays with its own account; this composer starts a new one.
    binding.switchAccount(accountId);
    draft.accountId = accountId;
    syncDraft();
    void identities.switchAccount(accountId);
    // A signature picked by hand stays; otherwise follow the new sender's default.
    if (!signatureTouched && editor) {
      const signature = mail.defaultSignature(accountId, signatureKindFor(draft.mode));
      signatureId = signature?.id ?? "";
      applySignature(editor, signature);
    }
  }

  function addFiles(picked: AttachmentFile[]) {
    const known = new Set(files.map((f) => f.path));
    files.push(...picked.filter((f) => !known.has(f.path)));
  }

  // Attachment changes wait for a save in flight, which re-reads the chips.
  async function removeForwarded(index: number) {
    await autosave.settle();
    forwarded = forwarded.filter((f) => f.index !== index);
  }

  async function removeFile(path: string) {
    await autosave.settle();
    files = files.filter((f) => f.path !== path);
  }

  async function attach() {
    error = null;
    try {
      const picked = await api.pickAttachments();
      await autosave.settle();
      addFiles(picked);
    } catch (e) {
      error = userMessage(e);
    }
  }

  async function addDropped(paths: string[]) {
    error = null;
    try {
      const described = await api.describeAttachments(paths);
      await autosave.settle();
      addFiles(described);
    } catch (e) {
      error = userMessage(e);
    }
  }

  async function send(retryConfirmed = false) {
    if (sending) return;
    const claimed = binding.forAccount(draft.accountId);
    if (claimed && isSendPending(claimed)) {
      error = tr(SEND_PENDING_EN, SEND_PENDING_ES);
      return;
    }
    if (uncertain && !retryConfirmed) {
      confirmRetry = true;
      return;
    }
    error = null;
    const to = parseAddressList(draft.to);
    const cc = parseAddressList(draft.cc);
    const bcc = parseAddressList(draft.bcc);
    if (!to.length && !cc.length && !bcc.length) {
      error = tr("Add at least one recipient.", "Agrega al menos un destinatario.");
      toEl?.focus();
      return;
    }
    const invalid = [...invalidRecipients(draft.to), ...invalidRecipients(draft.cc), ...invalidRecipients(draft.bcc)];
    if (invalid.length) {
      error = `${invalid.length === 1 ? tr("Check this address", "Revisa esta dirección") : tr("Check these addresses", "Revisa estas direcciones")}: ${invalid.join(", ")}`;
      return;
    }
    if (!to.length) {
      error = tr("Add at least one recipient in To.", "Agrega al menos un destinatario en Para.");
      toEl?.focus();
      return;
    }
    if (!editor) return;
    if (overLimit) {
      error = tr(`Attachments total ${formatSize(attachmentBytes)}; the limit is 25 MB.`, `Los archivos adjuntos suman ${formatSize(attachmentBytes)}; el límite es 25 MB.`);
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
    frozen = { html, text };
    sending = true;
    preparing = true;
    autosave.stop();
    try {
      await autosave.settle();
      if (savedKey !== null && (stateKey() !== savedKey || attachmentsStale)) await saveDraft().catch(() => {});
    } catch (e) {
      preparation.complete(null);
      sending = false;
      error = userMessage(e);
      autosave.start();
      return;
    } finally {
      preparing = false;
      frozen = null;
    }
    // A failed readback after the save leaves a stale attachment source: nothing is claimed or sent.
    if (attachmentsStale) {
      preparation.complete(null);
      sending = false;
      error = tr(
        "Could not read the attachments back from the saved draft. The message was not sent.",
        "No se pudieron leer los adjuntos del borrador guardado. El mensaje no se envió.",
      );
      toasts.error(error);
      autosave.start();
      return;
    }
    // From here to the outcome nothing saves or replaces the draft.
    const forward = draft.forward;
    const snapshot = { ...($state.snapshot(draft) as ComposeDraft), resume: null };
    const content = {
      html,
      text,
      attachments: files.map((f) => ({ path: f.path })),
      forward: forward && forwarded.length
        ? { message: forward.ref, indexes: forwarded.map((f) => f.index) }
        : null,
    };
    pending = true;
    const handle = startPendingSend({
      draft: snapshot,
      recipients: { to, cc, bcc },
      content,
      identityId: identityState.selectedId || null,
      saved: binding.forAccount(snapshot.accountId),
      restore: {
        files: $state.snapshot(files) as AttachmentFile[],
        forwarded: $state.snapshot(forwarded) as ForwardChip[],
        signatureId,
        signatureTouched,
        showCcBcc: showCcBcc || showCc || showBcc,
      },
    }, () => { if (!gone) pending = false; }, true);
    preparation.complete(handle);
    if (!handle) {
      pending = false;
      sending = false;
      toasts.error(tr(SEND_PENDING_EN, SEND_PENDING_ES));
      autosave.start();
      return;
    }
    pendingSend = handle;
    if (gone) handle.detach();
    try {
      // The backend removes the server draft once the message has been accepted.
      const result = await handle.result;
      if (!gone && result === "sent") {
        done = true;
        close();
      }
    } catch (e) {
      if (!gone) {
        uncertain = true;
        error = `${uncertainWarning()} ${userMessage(e)}`;
      }
    } finally {
      pendingSend = null;
      if (!gone) {
        pending = false;
        sending = false;
        if (!done) {
          autosave.start();
          if (savedKey !== null && stateKey() !== savedKey) autosave.touch();
        }
      }
    }
  }

  function onkeydown(event: KeyboardEvent) {
    // The modal handles Escape itself; inline, the form does.
    if (inline && event.key === "Escape" && !event.defaultPrevented) {
      event.preventDefault();
      event.stopPropagation();
      void requestClose();
      return;
    }
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void send();
    }
  }
</script>

{#snippet extras()}
    {#if toasts.items.some((toast) => toast.message === tr(QUIT_WAIT_EN, QUIT_WAIT_ES))}
      <p class="note" role="status">{tr(QUIT_WAIT_EN, QUIT_WAIT_ES)}</p>
    {/if}
    {#if files.length || forwarded.length}
      <ul class="chips" aria-label={tr("Attachments", "Archivos adjuntos")}>
        {#each forwarded as chip (chip.index)}
          <li class="chip">
            <Icon name="paperclip" size={13} />
            <span class="chip-name" title={chip.filename}>{chip.filename}</span>
            <span class="chip-size">{formatSize(chip.size)}</span>
            <button type="button" class="chip-x" aria-label={`${tr("Remove", "Quitar")} ${chip.filename}`} disabled={sending} onclick={() => void removeForwarded(chip.index)}><Icon name="x" size={12} /></button>
          </li>
        {/each}
        {#each files as file (file.path)}
          <li class="chip">
            <Icon name="paperclip" size={13} />
            <span class="chip-name" title={file.path}>{file.name}</span>
            <span class="chip-size">{formatSize(file.size)}</span>
            <button type="button" class="chip-x" aria-label={`${tr("Remove", "Quitar")} ${file.name}`} disabled={sending} onclick={() => void removeFile(file.path)}><Icon name="x" size={12} /></button>
          </li>
        {/each}
      </ul>
    {/if}
    {#if overLimit}
      <p class="note warn"><Icon name="alert" size={14} /> {tr(`Attachments total ${formatSize(attachmentBytes)}; the limit is 25 MB. Remove some files to send.`, `Los archivos adjuntos suman ${formatSize(attachmentBytes)}; el límite es 25 MB. Quita algunos archivos para enviar.`)}</p>
    {/if}
    {#if imagesBlocked}
      <div class="note" role="status">
        <Icon name="alert" size={14} />
        <span>{tr("Remote images in this draft are hidden. Saving is paused until you choose.", "Las imágenes remotas de este borrador están ocultas. El guardado queda en pausa hasta que elijas.")}</span>
        <button class="btn small" type="button" onclick={showImages} disabled={imagesBusy || stateKey() !== savedKey}>{tr("Show images", "Mostrar imágenes")}</button>
        <button class="btn small" type="button" onclick={removeImages}>{tr("Remove images and continue", "Quitar imágenes y continuar")}</button>
      </div>
    {/if}
    {#if error}
      <div class="alert" role="alert"><Icon name="alert" /> <span>{error}</span></div>
    {/if}
{/snippet}

{#snippet form()}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- the form only catches Ctrl+Enter and Escape that bubble up from its fields (no pointer action) -->
  <form
    class="composer"
    onsubmit={(e) => {
      e.preventDefault();
      void send();
    }}
    {onkeydown}
  >
    <header>
      <h2 id="{uid}-title">{titles[draft.mode]}</h2>
      <span class="grow"></span>
      <button class="icon-btn" type="button" aria-label={tr("Close", "Cerrar")} onclick={requestClose} disabled={(sending && !pending) || closing}><Icon name="x" /></button>
    </header>

    <div class="fields">
      {#if senderShown}
        <!-- One list: the account and, when it has several, its sender identities. -->
        <div class="row">
          <span>{tr("From", "De")}</span>
          <ThemedSelect label={tr("From", "De")} value={senderValue(draft.accountId, identityState.selectedId)} options={senders} disabled={sending || identityState.loading} onchange={chooseSender} />
        </div>
      {/if}
      {#if identityState.error}<div class="alert" role="alert">{tr("Could not load identities:", "No se pudieron cargar las identidades:")} {identityState.error}</div>{/if}
      <div class="row">
        <span>{tr("To", "Para")}</span>
        <RecipientInput label={tr("To", "Para")} id="to" bind:input={toEl} bind:value={draft.to} memory={mail.accounts.recipientMemory} accountId={draft.accountId} placeholder="name@example.com, …" disabled={sending} />
        {#if !showCcBcc}
          <button class="cc-toggle" type="button" onclick={() => (showCcBcc = true)}>{tr("Cc Bcc", "Cc Cco")}</button>
        {/if}
      </div>
      {#if showCcBcc}
        <div class="row">
          <span>Cc</span>
          <RecipientInput label="Cc" id="cc" bind:value={draft.cc} memory={mail.accounts.recipientMemory} accountId={draft.accountId} disabled={sending} />
        </div>
        <div class="row">
          <span>{tr("Bcc", "Cco")}</span>
          <RecipientInput label={tr("Bcc", "Cco")} id="bcc" bind:value={draft.bcc} memory={mail.accounts.recipientMemory} accountId={draft.accountId} disabled={sending} />
        </div>
      {/if}
      <label class="row">
        <span>{tr("Subject", "Asunto")}</span>
        <input class="bare subject" bind:value={draft.subject} disabled={sending} />
      </label>
      {#if mail.prefs.signatures.length}
        <div class="row">
          <span>{tr("Signature", "Firma")}</span>
          <ThemedSelect label={tr("Signature", "Firma")} value={signatureId} options={[{ value: "", label: tr("No signature", "Sin firma") }, ...mail.prefs.signatures.map((s) => ({ value: s.id, label: s.name }))]} disabled={sending || !editorReady} onchange={chooseSignature} />
        </div>
      {/if}
    </div>

    {#if editorReady}
      <div class="editor-wrap">
        <RichTextEditor content={initialContent} label={tr("Message body", "Cuerpo del mensaje")} disabled={sending} onchange={(html) => (editorHtml = html)} onready={editorReadyHandler}>
          {#snippet extra()}
            <button class="attach" type="button" onclick={attach} disabled={sending} title={tr("Attach files", "Adjuntar archivos")}><Icon name="paperclip" size={15} /> {tr("Attach", "Adjuntar")}</button>
          {/snippet}
        </RichTextEditor>
      </div>
    {:else}
      <div class="body-loading" aria-busy="true"></div>
    {/if}

    {@render extras()}

    {#if pending && !inline}
      <!-- A modal makes the page (and its toasts) inert, so it keeps its own undo. -->
      <p class="note" role="status">{tr("Sending in 5 seconds. Undo to cancel and keep editing.", "Se enviará en 5 segundos. Deshaz el envío para cancelarlo y seguir editando.")}</p>
    {/if}
    <footer>
      <button class="btn primary" type="submit" disabled={sending || !editorReady || overLimit}>
        {#if preparing}<span class="spinner"></span> {tr("Saving draft…", "Guardando borrador…")}{:else if pending}{tr("Waiting…", "Esperando…")}{:else if sending}<span class="spinner"></span> {tr("Sending…", "Enviando…")}{:else}<Icon name="sent" size={15} /> {tr("Send", "Enviar")}{/if}
      </button>
      <button class="btn quiet" type="button" onclick={() => (confirm = "discard")} disabled={sending || closing}>{tr("Discard", "Descartar")}</button>
      {#if pending && !inline}<button class="btn" type="button" onclick={() => pendingSend?.cancel()}>{tr("Undo send", "Deshacer envío")}</button>{/if}
      <span class="hint"><kbd>Ctrl</kbd> + <kbd>Enter</kbd></span>
      <span class="grow"></span>
      <span class="draft-status" role="status" aria-live="polite">
        {#if draftStatus === "saving"}{tr("Saving draft…", "Guardando borrador…")}
        {:else if draftStatus === "saved"}{tr("Draft saved", "Borrador guardado")}
        {:else if draftStatus === "error"}<span class="warn">{tr("Draft not saved:", "No se guardó el borrador:")} {draftError}</span>{/if}
      </span>
    </footer>

    {#if dragging}
      <div class="drop" aria-hidden="true"><Icon name="paperclip" size={20} /> {tr("Drop files to attach", "Suelta archivos para adjuntarlos")}</div>
    {/if}
  </form>
{/snippet}

{#snippet inlineForm()}
  <div class="inline-composer" role="region" aria-label={titles[draft.mode]}>
    {#if cmdTarget}
      <!-- svelte-ignore a11y_interactive_supports_focus, a11y_no_noninteractive_element_interactions -- the toolbar only forwards the composer's shortcut keys (onkeydown) and is itself a labelled toolbar -->
      <div class="cmdbar" role="toolbar" aria-label={tr("Compose commands", "Comandos de redacción")} use:portal={cmdTarget} {onkeydown}>
        <button class="cmd primary" type="button" onclick={() => void send()} disabled={sending || !editorReady || overLimit}>
          {#if preparing}<span class="spinner"></span> {tr("Saving draft…", "Guardando borrador…")}{:else if pending}{tr("Waiting…", "Esperando…")}{:else if sending}<span class="spinner"></span> {tr("Sending…", "Enviando…")}{:else}<Icon name="sent" size={16} /> {tr("Send", "Enviar")}{/if}
        </button>
        <span class="sep" aria-hidden="true"></span>
        <button class="cmd" type="button" onclick={attach} disabled={sending} title={tr("Attach files", "Adjuntar archivos")}><Icon name="paperclip" size={16} /> <span class="lbl">{tr("Attach", "Adjuntar")}</span></button>
        <button class="cmd" type="button" aria-haspopup="menu" onclick={(e) => openMenu(e, tr("Signature", "Firma"), signatureItems())} disabled={sending || !editorReady} title={tr("Signature", "Firma")}><Icon name="compose" size={16} /> <span class="lbl">{tr("Signature", "Firma")}</span> <Icon name="chevronDown" size={12} /></button>
        <button class={["cmd", showFormat && "on"]} type="button" aria-pressed={showFormat} onclick={() => (showFormat = !showFormat)} disabled={sending} title={tr("Formatting", "Formato")}><span class="aa" aria-hidden="true">Aa</span> <span class="lbl">{tr("Format", "Formato")}</span></button>
        <button class="cmd icon" type="button" aria-haspopup="menu" aria-label={tr("More actions", "Más acciones")} title={tr("More actions", "Más acciones")} onclick={(e) => openMenu(e, tr("More actions", "Más acciones"), moreItems())} disabled={sending || closing}><Icon name="more" size={16} /></button>
        <span class="grow"></span>
        <span class="draft-status" role="status" aria-live="polite">
          {#if draftStatus === "saving"}{tr("Saving draft…", "Guardando borrador…")}
          {:else if draftStatus === "saved"}{tr("Draft saved", "Borrador guardado")}
          {:else if draftStatus === "error"}<span class="warn">{tr("Draft not saved:", "No se guardó el borrador:")} {draftError}</span>{/if}
        </span>
        <button class="cmd danger" type="button" onclick={() => (confirm = "discard")} disabled={sending || closing}><Icon name="trash" size={16} /> <span class="lbl">{tr("Discard", "Descartar")}</span></button>
      </div>
    {/if}

    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- the panel form only catches the composer's shortcut keys that bubble up from its fields -->
    <form class="panel" onsubmit={(e) => { e.preventDefault(); void send(); }} {onkeydown}>
      <input class="subject-line" bind:value={draft.subject} disabled={sending} aria-label={tr("Subject", "Asunto")} />
      {#if senderShown}
        <div class="rl from">
          <span class="lbl-f">{tr("From", "De")}:</span>
          <ThemedSelect label={tr("From", "De")} value={senderValue(draft.accountId, identityState.selectedId)} options={senders} disabled={sending || identityState.loading} onchange={chooseSender} />
        </div>
      {/if}
      {#if identityState.error}<div class="alert" role="alert">{tr("Could not load identities:", "No se pudieron cargar las identidades:")} {identityState.error}</div>{/if}
      <div class="rl">
        <span class="lbl-f">{tr("To", "Para")}</span>
        <RecipientChips label={tr("To", "Para")} id="to" bind:input={toEl} bind:value={draft.to} memory={mail.accounts.recipientMemory} accountId={draft.accountId} disabled={sending} />
        <button class="lnk" type="button" aria-pressed={showBcc} onclick={toggleBcc}>{tr("Bcc", "Cco")}</button>
      </div>
      {#if showCc}
        <div class="rl">
          <span class="lbl-f">Cc</span>
          <RecipientChips label="Cc" id="cc" bind:value={draft.cc} memory={mail.accounts.recipientMemory} accountId={draft.accountId} disabled={sending} />
        </div>
      {/if}
      {#if showBcc}
        <div class="rl">
          <span class="lbl-f">{tr("Bcc", "Cco")}</span>
          <RecipientChips label={tr("Bcc", "Cco")} id="bcc" bind:value={draft.bcc} memory={mail.accounts.recipientMemory} accountId={draft.accountId} disabled={sending} />
        </div>
      {/if}

      {#if editorReady}
        <RichTextEditor flush hideQuote showToolbar={showFormat} content={initialContent} label={tr("Message body", "Cuerpo del mensaje")} disabled={sending} onchange={(html) => (editorHtml = html)} onready={editorReadyHandler} />
      {:else}
        <div class="body-loading" aria-busy="true"></div>
      {/if}

      {@render extras()}

      {#if original}
        <section class="orig" aria-label={tr("Original message", "Mensaje original")}>
          <div class="divider"><span>{tr(`Original message from ${original.sender}`, `Mensaje original de ${original.sender}`)}</span></div>
          <div class="orig-meta">{original.date}{original.subject ? ` · ${original.subject}` : ""}</div>
          {#if showOriginal}
            <div class="orig-full">
              {#if original.html}
                <MessageFrame html={original.html} title={tr(`Original message: ${original.subject}`, `Mensaje original: ${original.subject}`)} />
              {:else}
                <pre class="orig-text">{original.text}</pre>
              {/if}
            </div>
          {:else}
            <div class="clamp">{original.text}</div>
          {/if}
          <button class="lnk" type="button" aria-expanded={showOriginal} onclick={() => (showOriginal = !showOriginal)}>{showOriginal ? tr("Show less", "Mostrar menos") : tr("Show all", "Mostrar todo")}</button>
        </section>
      {/if}

      {#if dragging}
        <div class="drop" aria-hidden="true"><Icon name="paperclip" size={20} /> {tr("Drop files to attach", "Suelta archivos para adjuntarlos")}</div>
      {/if}
    </form>
    {#if menu}
      <Menu x={menu.x} y={menu.y} label={menu.label} items={menu.items} onclose={() => (menu = null)} />
    {/if}
  </div>
{/snippet}

{#if active}
  {#if inline}
    {@render inlineForm()}
  {:else}
    <Modal labelledby="{uid}-title" width="760px" onrequestclose={requestClose}>{@render form()}</Modal>
  {/if}
{/if}

{#if confirm === "discard"}
  <ConfirmDialog
    title={hasDraft ? tr("Discard this draft?", "¿Descartar este borrador?") : tr("Discard this message?", "¿Descartar este mensaje?")}
    message={hasDraft
      ? tr("The draft saved on the server will be deleted.", "Se eliminará el borrador guardado en el servidor.")
      : tr("Your changes will be lost. Nothing was saved to the server.", "Se perderán tus cambios. No se guardó nada en el servidor.")}
    confirmLabel={tr("Discard", "Descartar")}
    danger
    onconfirm={() => void discard()}
    oncancel={() => (confirm = null)}
  />
{:else if confirm === "unsaved"}
  <ConfirmDialog
    title={tr("Draft could not be saved", "No se pudo guardar el borrador")}
    message={tr(`${draftError} Keep editing, or discard your latest changes.`, `${draftError} Sigue editando o descarta tus últimos cambios.`)}
    confirmLabel={tr("Discard changes", "Descartar cambios")}
    danger
    onconfirm={() => { confirm = null; autosave.stop(); close(); }}
    oncancel={() => (confirm = null)}
  />
{/if}

{#if confirmRetry}
  <ConfirmDialog
    title={tr("Send again?", "¿Enviar de nuevo?")}
    message={tr("The previous delivery may have succeeded. Check Sent first to avoid sending a duplicate.", "Es posible que el envío anterior se haya completado. Revisa Enviados para evitar enviar un duplicado.")}
    confirmLabel={tr("Send again", "Enviar de nuevo")}
    danger
    onconfirm={() => { confirmRetry = false; void send(true); }}
    oncancel={() => (confirmRetry = false)}
  />
{/if}

<style>
  .composer {
    position: relative;
    display: flex;
    flex-direction: column;
    height: min(720px, calc(100vh - 48px));
  }
  /* Inline reply: flush with the reader, which is the only scroller. */
  .inline-composer {
    margin: var(--space-4) 0 0;
  }
  .panel {
    position: relative;
    display: flex;
    flex-direction: column;
  }
  .subject-line {
    width: 100%;
    margin: 0 0 var(--space-3);
    padding: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-family: var(--font-display);
    font-size: var(--text-xl);
    font-weight: 600;
    line-height: 1.3;
  }
  .subject-line:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
    border-radius: var(--radius-sm);
  }
  .rl {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 36px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .rl:focus-within {
    border-bottom-color: var(--border-focus);
  }
  .lbl-f {
    flex: none;
    width: 36px;
    color: var(--text-secondary);
  }
  .rl.from .bare {
    height: 32px;
  }
  .lnk {
    flex: none;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-link);
    font-weight: 500;
  }
  .lnk:hover {
    background: var(--action-quiet-hover);
  }
  .panel .chips {
    margin: 0;
    padding: var(--space-2) 0 0;
    border-top: 0;
    max-height: none;
    overflow: visible;
  }
  .panel .note,
  .panel .alert {
    margin-left: 0;
    margin-right: 0;
  }
  .orig {
    margin-top: var(--space-2);
    color: var(--text-secondary);
  }
  .divider {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 8px;
    font-size: var(--text-sm);
    font-weight: 600;
  }
  .divider::before,
  .divider::after {
    content: "";
    flex: 1;
    height: 1px;
    background: var(--border-default);
  }
  .divider::before {
    flex: 0 0 16px;
  }
  .orig-meta {
    margin-bottom: 8px;
    font-size: var(--text-sm);
  }
  .clamp {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: var(--text-md);
  }
  .orig-text {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font: inherit;
  }
  .orig .lnk {
    margin: 6px 0 0 -6px;
  }
  /* Command bar: lives in the reader's toolbar slot while replying. */
  .cmdbar {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .cmd {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 32px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-primary);
    font-weight: 500;
    white-space: nowrap;
  }
  .cmd:hover:not(:disabled) {
    background: var(--action-quiet-hover);
  }
  .cmd:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: -2px;
  }
  .cmd:disabled {
    opacity: 0.5;
  }
  .cmd.icon {
    width: 32px;
    padding: 0;
    justify-content: center;
    color: var(--text-secondary);
  }
  .cmd.on {
    background: var(--nav-selected, var(--selection-rest));
    color: var(--text-link);
  }
  .cmd.primary {
    padding: 0 16px;
    margin-right: 2px;
    background: var(--action-primary);
    color: var(--action-primary-text);
    font-weight: 600;
  }
  .cmd.primary:hover:not(:disabled) {
    background: var(--action-primary-hover);
  }
  .cmd.danger {
    color: var(--status-danger);
  }
  .cmd.danger:hover:not(:disabled) {
    background: var(--status-danger-bg);
  }
  .aa {
    font-weight: 700;
    font-size: var(--text-md);
    letter-spacing: -0.02em;
  }
  .cmdbar .sep {
    width: 1px;
    height: 20px;
    margin: 0 var(--space-2);
    background: var(--border-default);
  }
  /* Narrow pane: icons only, except Discard, which stays a word. */
  @container (max-width: 760px) {
    .cmd:not(.danger) .lbl {
      display: none;
    }
    /* No room for the status text: hide it rather than truncate it to "B…". */
    .cmdbar .draft-status {
      display: none;
    }
  }
  .cmdbar .draft-status {
    margin-right: var(--space-2);
    min-width: 0;
    flex: 0 1 auto;
  }
  .editor-wrap {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  .attach {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .attach:hover:not(:disabled) {
    background: var(--action-quiet-hover);
    color: var(--text-primary);
  }
  .attach:disabled {
    opacity: 0.5;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-3) var(--space-2) var(--space-5);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    font-family: var(--font-display);
  }
  .fields {
    padding: 0 var(--space-5);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 38px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .row:focus-within {
    border-bottom-color: var(--border-focus);
  }
  .row > span {
    flex: none;
    width: 56px;
    color: var(--text-secondary);
  }
  .bare {
    flex: 1;
    min-width: 0;
    height: 36px;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--text-primary);
  }
  .subject {
    font-weight: 500;
  }
  .cc-toggle {
    flex: none;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .cc-toggle:hover {
    background: var(--action-quiet-hover);
    color: var(--text-primary);
  }
  .body-loading {
    flex: 1;
    min-height: 160px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: 0;
    padding: var(--space-2) var(--space-5);
    list-style: none;
    border-top: 1px solid var(--border-subtle);
    max-height: 96px;
    overflow-y: auto;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 260px;
    padding: 2px 4px 2px 8px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-pill);
    background: var(--surface-subtle);
    font-size: var(--text-sm);
  }
  .chip-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip-size {
    flex: none;
    color: var(--text-secondary);
  }
  .chip-x {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border: 0;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-secondary);
  }
  .chip-x:hover:not(:disabled) {
    background: var(--action-quiet-hover);
    color: var(--text-primary);
  }
  .drop {
    position: absolute;
    inset: 0;
    z-index: 5;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    border: 2px dashed var(--border-focus);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--surface-base) 88%, transparent);
    color: var(--text-primary);
    font-size: var(--text-lg);
    pointer-events: none;
  }
  .warn {
    color: var(--status-danger);
  }
  .note {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 var(--space-5) var(--space-2);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .alert {
    margin: 0 var(--space-5) var(--space-2);
  }
  footer {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--surface-subtle);
  }
  .grow {
    flex: 1;
  }
  .draft-status {
    min-width: 0;
    max-width: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
</style>
