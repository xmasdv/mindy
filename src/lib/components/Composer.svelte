<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import type { Editor } from "@tiptap/core";
  import { api, errorMessage, isTauri } from "#lib/api";
  import { applySignature, composeHtml } from "#lib/editor/extensions";
  import { formatSize, invalidRecipients, parseAddressList, type ComposeDraft, type ForwardChip } from "#lib/format";
  import { mail } from "#lib/store.svelte";
  import { createUndoSend, UNDO_SEND_MS } from "#lib/undo-send";
  import { showUndoSendToast } from "#lib/compose-undo";
  import { putHandoff, takeHandoff } from "#lib/compose-handoff";
  import { parseSender, senderOptions, senderValue, showSender } from "#lib/compose-sender";
  import { AUTOSAVE_DELAY_MS, createAutosave, createDraftBinding, discardDraft, saveBeforeClose, validRecipients } from "#lib/drafts";
  import { toasts } from "#lib/toast.svelte";
  import { IdentitySelection, type IdentitySelectionState } from "#lib/identity-selection";
  import type { AttachmentFile, OutgoingMessage } from "#lib/types";
  import { onMount, untrack } from "svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import RichTextEditor from "./RichTextEditor.svelte";
  import RecipientInput from "./RecipientInput.svelte";

  /** Same limit the backend enforces on the attachments of one message. */
  const MAX_ATTACHMENT_BYTES = 25 * 1024 * 1024;

  let { draft: initial, inline = false }: { draft: ComposeDraft; inline?: boolean } = $props();

  // The page mounts one composer for every draft; while the reply is inline in the
  // reader, that one stays idle and the reader's own (inline) composer does the work.
  const active = untrack(() => inline || !mail.composeInline);
  // A reply moved out of the inline composer arrives with its work in progress.
  const handoff = untrack(() => (active && !inline ? takeHandoff() : null));

  // Local editable copy; the initial snapshot decides "dirty".
  const start = untrack(() => $state.snapshot(initial)) as ComposeDraft;
  let draft = $state<ComposeDraft>({ ...start, references: [...start.references] });
  let showCcBcc = $state(handoff?.showCcBcc ?? !!(start.cc || start.bcc));
  let sending = $state(false);
  let pending = $state(false);
  let uncertain = $state(false);
  let confirmRetry = $state(false);
  const delayedSend = createUndoSend(async (dispatch: () => Promise<void>) => {
    pending = false;
    await dispatch();
  }, UNDO_SEND_MS);
  let error = $state<string | null>(null);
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

  const senders = $derived(senderOptions(mail.accounts, draft.accountId, identityState.identities, draft.mode === "new"));
  const senderShown = $derived(showSender(mail.accounts, identityState.identities));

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
    if (inline) mail.inlineCloser = async () => {
      await requestClose();
      return finished;
    };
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
      const signature = carried ? null : mail.defaultSignature(start.accountId);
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
        mail.inlineCloser = null;
        // The reader went away (message deleted, folder changed): keep the work in the server draft.
        if (!finished && !done && !sending) void autosave.flush().catch(() => {});
      }
      autosave.stop();
      delayedSend.cancel();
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
      if (handoff) ed.commands.focus("end");
      else if (start.mode === "reply" || start.mode === "replyAll") ed.commands.focus("start");
      else toEl?.focus();
    });
  }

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
      showCcBcc,
      imagesBlocked,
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
      body: editor?.getText() ?? "",
      html: editor?.getHTML() ?? "",
      inReplyTo: draft.inReplyTo,
      references: [...draft.references],
      attachments: files.map((f) => ({ path: f.path })),
      forwardAttachments: forward && forwarded.length
        ? { accountId: forward.accountId, folder: forward.folder, uid: forward.uid, indexes: forwarded.map((f) => f.index) }
        : undefined,
    };
  }

  /**
   * Once saved, every attachment lives in the server draft: the chips are read
   * back from it (the same mechanism as forwarded attachments) and later saves
   * copy them from there. Files added meanwhile are kept as files.
   */
  async function adoptDraftAttachments(uid: number, savedPaths: Set<string>) {
    const detail = await api.getDraft(draft.accountId, uid);
    const attachments = detail.message.attachments;
    draft.forward = attachments.length
      ? { accountId: draft.accountId, folder: detail.message.folder, uid, attachments: [] }
      : null;
    forwarded = attachments.map((a) => ({ index: a.index, filename: a.filename, size: a.size }));
    files = files.filter((f) => !savedPaths.has(f.path));
    attachmentsStale = false;
  }

  async function saveDraft() {
    if (done || sending || !editor || !editorReady) return;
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
        await adoptDraftAttachments(current.uid, new Set(files.map((f) => f.path)));
      } catch (e) {
        draftStatus = "error";
        draftError = errorMessage(e);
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
      const saved = await api.saveDraft(message, previous);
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
        await adoptDraftAttachments(saved.draft.uid, savedPaths);
      }
      // Edits (or a change that reverted to an older text) made during the save.
      if (stateKey() !== savedKey) autosave.touch();
    } catch (e) {
      draftStatus = "error";
      draftError = errorMessage(e);
      throw e;
    }
  }

  /** Closing keeps the work: the draft is saved to the server first. */
  async function requestClose() {
    if (pending) {
      delayedSend.cancel();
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
      const outcome = await discardDraft(binding, accountId, (saved) => api.deleteDraft(accountId, saved));
      if (outcome === "kept") {
        toasts.info(tr(
          "The saved draft was kept in Drafts: the server lacks UIDPLUS or the folder changed.",
          "El borrador guardado se conservó en Borradores: el servidor no admite UIDPLUS o la carpeta cambió.",
        ));
      }
      if (outcome !== "none") void mail.draftsChanged(accountId);
    } catch (e) {
      error = tr(`Could not delete the draft: ${errorMessage(e)}`, `No se pudo eliminar el borrador: ${errorMessage(e)}`);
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
      const detail = await api.getDraft(draft.accountId, current.uid, true);
      editor.commands.setContent(detail.message.html);
      editorHtml = editor.getHTML();
      savedKey = stateKey();
      imagesBlocked = false;
    } catch (e) {
      error = errorMessage(e);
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
    if (editor) applySignature(editor, mail.signatures.find((s) => s.id === id) ?? null);
  }

  function chooseAccount(accountId: string) {
    // A saved draft stays with its own account; this composer starts a new one.
    binding.switchAccount(accountId);
    draft.accountId = accountId;
    syncDraft();
    void identities.switchAccount(accountId);
    // A signature picked by hand stays; otherwise follow the new sender's default.
    if (!signatureTouched && editor) {
      const signature = mail.defaultSignature(accountId);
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
      error = errorMessage(e);
    }
  }

  async function addDropped(paths: string[]) {
    error = null;
    try {
      const described = await api.describeAttachments(paths);
      await autosave.settle();
      addFiles(described);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function send(retryConfirmed = false) {
    if (sending) return;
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
    // No autosave may rewrite the draft while the message is on its way.
    sending = true;
    autosave.stop();
    await autosave.settle();
    const forward = draft.forward;
    const snapshot = $state.snapshot(draft) as ComposeDraft;
    const content = {
      html: editor.getHTML(),
      text: editor.getText(),
      attachments: files.map((f) => ({ path: f.path })),
      forward: forward && forwarded.length
        ? { accountId: forward.accountId, folder: forward.folder, uid: forward.uid, indexes: forwarded.map((f) => f.index) }
        : null,
    };
    pending = true;
    const undoToast = showUndoSendToast(() => delayedSend.cancel());
    try {
      const identityId = identityState.selectedId || null;
      // The backend removes the server draft once the message has been accepted.
      const result = await delayedSend.start(() => mail.send(snapshot, { to, cc, bcc }, content, identityId, binding.forAccount(snapshot.accountId)));
      if (result === "sent") {
        done = true;
        close();
      }
    } catch (e) {
      uncertain = true;
      error = `${tr("Delivery may have succeeded. Check Sent before retrying.", "Es posible que el envío se haya completado. Revisa Enviados antes de volver a intentarlo.")} ${errorMessage(e)}`;
    } finally {
      toasts.dismiss(undoToast);
      pending = false;
      sending = false;
      if (!done) {
        autosave.start();
        if (savedKey !== null && stateKey() !== savedKey) autosave.touch();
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

{#snippet form()}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <form
    class="composer"
    onsubmit={(e) => {
      e.preventDefault();
      void send();
    }}
    {onkeydown}
  >
    <header>
      <h2>{titles[draft.mode]}</h2>
      <span class="grow"></span>
      {#if inline}
        <button class="btn quiet small" type="button" onclick={() => void popOut()} disabled={sending || closing || !editorReady} title={tr("Continue in a separate window", "Continuar en una ventana aparte")}>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" /></svg>
          {tr("Open in window", "Abrir en ventana")}
        </button>
      {/if}
      <button class="icon-btn" type="button" aria-label={tr("Close", "Cerrar")} onclick={requestClose} disabled={(sending && !pending) || closing}><Icon name="x" /></button>
    </header>

    <div class="fields">
      {#if senderShown}
        <!-- One list: the account and, when it has several, its sender identities. -->
        <label class="row">
          <span>{tr("From", "De")}</span>
          <select class="bare" aria-label={tr("From", "De")} value={senderValue(draft.accountId, identityState.selectedId)} onchange={(e) => chooseSender(e.currentTarget.value)} disabled={sending || identityState.loading}>
            {#each senders as option (option.value)}
              <option value={option.value}>{option.label}</option>
            {/each}
          </select>
        </label>
      {/if}
      {#if identityState.error}<div class="alert" role="alert">{tr("Could not load identities:", "No se pudieron cargar las identidades:")} {identityState.error}</div>{/if}
      <div class="row">
        <span>{tr("To", "Para")}</span>
        <RecipientInput label={tr("To", "Para")} id="to" bind:input={toEl} bind:value={draft.to} memory={mail.recipientMemory} accountId={draft.accountId} placeholder="name@example.com, …" disabled={sending} />
        {#if !showCcBcc}
          <button class="cc-toggle" type="button" onclick={() => (showCcBcc = true)}>{tr("Cc Bcc", "Cc Cco")}</button>
        {/if}
      </div>
      {#if showCcBcc}
        <div class="row">
          <span>Cc</span>
          <RecipientInput label="Cc" id="cc" bind:value={draft.cc} memory={mail.recipientMemory} accountId={draft.accountId} disabled={sending} />
        </div>
        <div class="row">
          <span>{tr("Bcc", "Cco")}</span>
          <RecipientInput label={tr("Bcc", "Cco")} id="bcc" bind:value={draft.bcc} memory={mail.recipientMemory} accountId={draft.accountId} disabled={sending} />
        </div>
      {/if}
      <label class="row">
        <span>{tr("Subject", "Asunto")}</span>
        <input class="bare subject" bind:value={draft.subject} disabled={sending} />
      </label>
      {#if mail.signatures.length}
        <label class="row">
          <span>{tr("Signature", "Firma")}</span>
          <select class="bare" value={signatureId} onchange={(e) => chooseSignature(e.currentTarget.value)} disabled={sending || !editorReady} aria-label={tr("Signature", "Firma")}>
            <option value="">{tr("No signature", "Sin firma")}</option>
            {#each mail.signatures as s (s.id)}
              <option value={s.id}>{s.name}</option>
            {/each}
          </select>
        </label>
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

    {#if pending && !inline}
      <!-- A modal makes the page (and its toasts) inert, so it keeps its own undo. -->
      <p class="note" role="status">{tr("Sending in 5 seconds. Undo or close to cancel and keep editing.", "Se enviará en 5 segundos. Deshaz el envío o cierra para cancelarlo y seguir editando.")}</p>
    {/if}
    <footer>
      <button class="btn primary" type="submit" disabled={sending || !editorReady || overLimit}>
        {#if pending}{tr("Waiting…", "Esperando…")}{:else if sending}<span class="spinner"></span> {tr("Sending…", "Enviando…")}{:else}<Icon name="sent" size={15} /> {tr("Send", "Enviar")}{/if}
      </button>
      <button class="btn quiet" type="button" onclick={() => (confirm = "discard")} disabled={sending || closing}>{tr("Discard", "Descartar")}</button>
      {#if pending && !inline}<button class="btn" type="button" onclick={() => delayedSend.cancel()}>{tr("Undo send", "Deshacer envío")}</button>{/if}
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

{#if active}
  {#if inline}
    <div class="inline-composer" role="region" aria-label={titles[draft.mode]}>{@render form()}</div>
  {:else}
    <Modal label={titles[draft.mode]} width="760px" onrequestclose={requestClose}>{@render form()}</Modal>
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
  .inline-composer {
    margin: var(--space-4) 0;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-lg);
    background: var(--surface-base);
    box-shadow: var(--overlay-shadow);
    overflow: hidden;
  }
  .inline-composer .composer {
    height: auto;
  }
  .editor-wrap {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  .inline-composer .editor-wrap {
    flex: none;
    height: clamp(220px, 38vh, 420px);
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
  select.bare {
    padding: 0;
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
    color: #b42318;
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
