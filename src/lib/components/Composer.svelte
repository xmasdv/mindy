<script lang="ts">
  import { tr } from "$lib/locale.svelte";
  import type { Editor } from "@tiptap/core";
  import { api, errorMessage, isTauri } from "$lib/api";
  import { applySignature, composeHtml } from "$lib/editor/extensions";
  import { formatSize, invalidRecipients, parseAddressList, type ComposeDraft, type ForwardChip } from "$lib/format";
  import { mail } from "$lib/store.svelte";
  import { createUndoSend } from "$lib/undo-send";
  import { IdentitySelection, type IdentitySelectionState } from "$lib/identity-selection";
  import type { AttachmentFile } from "$lib/types";
  import { onMount, untrack } from "svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import RichTextEditor from "./RichTextEditor.svelte";
  import RecipientInput from "./RecipientInput.svelte";

  /** Same limit the backend enforces on the attachments of one message. */
  const MAX_ATTACHMENT_BYTES = 25 * 1024 * 1024;

  let { draft: initial }: { draft: ComposeDraft } = $props();

  // Local editable copy; the initial snapshot decides "dirty".
  const start = untrack(() => $state.snapshot(initial)) as ComposeDraft;
  let draft = $state<ComposeDraft>({ ...start, references: [...start.references] });
  let showCcBcc = $state(!!(start.cc || start.bcc));
  let sending = $state(false);
  let pending = $state(false);
  let uncertain = $state(false);
  let confirmRetry = $state(false);
  const delayedSend = createUndoSend(async (dispatch: () => Promise<void>) => {
    pending = false;
    await dispatch();
  }, 5000);
  let error = $state<string | null>(null);
  let confirmDiscard = $state(false);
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
  let signatureId = $state("");
  let signatureTouched = false;

  // Attachments: files from disk, and the original's attachments when forwarding.
  let files = $state<AttachmentFile[]>([]);
  let forwarded = $state<ForwardChip[]>(start.forward ? start.forward.attachments.map((a) => ({ ...a })) : []);
  let dragging = $state(false);

  const titles = $derived({ new: tr("New message", "Nuevo mensaje"), reply: tr("Reply", "Responder"), replyAll: tr("Reply all", "Responder a todos"), forward: tr("Forward", "Reenviar") });

  const dirty = $derived(
    draft.to !== start.to ||
      draft.cc !== start.cc ||
      draft.bcc !== start.bcc ||
      draft.subject !== start.subject ||
      (editorReady && editorHtml !== initialHtml) ||
      files.length > 0 ||
      forwarded.length !== (start.forward?.attachments.length ?? 0),
  );

  const attachmentBytes = $derived(
    files.reduce((sum, f) => sum + f.size, 0) + forwarded.reduce((sum, f) => sum + f.size, 0),
  );
  const overLimit = $derived(attachmentBytes > MAX_ATTACHMENT_BYTES);

  onMount(() => {
    let alive = true;
    void identities.switchAccount(start.accountId);
    void mail.ensureSignatures().then(() => {
      if (!alive) return;
      const signature = mail.defaultSignature(start.accountId);
      signatureId = signature?.id ?? "";
      initialContent = composeHtml(signature, start.quote);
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
      delayedSend.cancel();
      unlisten?.();
    };
  });

  function editorReadyHandler(ed: Editor) {
    editor = ed;
    initialHtml = ed.getHTML();
    editorHtml = initialHtml;
    // Replies start in the body (before the quote); others in To.
    requestAnimationFrame(() => {
      if (start.mode === "reply" || start.mode === "replyAll") ed.commands.focus("start");
      else toEl?.focus();
    });
  }

  function close() {
    mail.compose = null;
  }

  function requestClose() {
    if (pending) {
      delayedSend.cancel();
      return;
    }
    if (sending) return;
    if (dirty) confirmDiscard = true;
    else close();
  }

  function chooseSignature(id: string) {
    signatureId = id;
    signatureTouched = true;
    if (editor) applySignature(editor, mail.signatures.find((s) => s.id === id) ?? null);
  }

  function chooseAccount(accountId: string) {
    draft.accountId = accountId;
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

  async function attach() {
    error = null;
    try {
      addFiles(await api.pickAttachments());
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function addDropped(paths: string[]) {
    error = null;
    try {
      addFiles(await api.describeAttachments(paths));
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
    sending = true;
    pending = true;
    try {
      const identityId = identityState.selectedId || null;
      const result = await delayedSend.start(() => mail.send(snapshot, { to, cc, bcc }, content, identityId));
      if (result === "sent") close();
    } catch (e) {
      uncertain = true;
      error = `${tr("Delivery may have succeeded. Check Sent before retrying.", "Es posible que el envío se haya completado. Revisa Enviados antes de volver a intentarlo.")} ${errorMessage(e)}`;
    } finally {
      pending = false;
      sending = false;
    }
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void send();
    }
  }
</script>

<Modal label={titles[draft.mode]} width="760px" onrequestclose={requestClose}>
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
      <button class="icon-btn" type="button" aria-label={tr("Close", "Cerrar")} onclick={requestClose} disabled={sending && !pending}><Icon name="x" /></button>
    </header>

    <div class="fields">
      {#if mail.accounts.length > 1}
        <label class="row">
          <span>{tr("From", "De")}</span>
          <select class="bare" value={draft.accountId} onchange={(e) => chooseAccount(e.currentTarget.value)} disabled={sending || draft.mode !== "new"}>
            {#each mail.accounts as a (a.id)}
              <option value={a.id}>{a.displayName ? `${a.displayName} <${a.email}>` : a.email}</option>
            {/each}
          </select>
        </label>
      {/if}
      <label class="row">
        <span>{tr("Identity", "Identidad")}</span>
        <select class="bare" aria-label={tr("Sender identity", "Identidad del remitente")} value={identityState.selectedId} onchange={(e) => identities.select(e.currentTarget.value)} disabled={sending || identityState.loading}>
          <option value="">{tr("Account default", "Predeterminada de la cuenta")}</option>
          {#each identityState.identities as identity (identity.id)}
            <option value={identity.id}>{identity.displayName ? `${identity.displayName} <${identity.email}>` : identity.email}</option>
          {/each}
        </select>
      </label>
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
      <RichTextEditor content={initialContent} label={tr("Message body", "Cuerpo del mensaje")} disabled={sending} onchange={(html) => (editorHtml = html)} onready={editorReadyHandler} />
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
            <button type="button" class="chip-x" aria-label={`${tr("Remove", "Quitar")} ${chip.filename}`} disabled={sending} onclick={() => (forwarded = forwarded.filter((f) => f.index !== chip.index))}><Icon name="x" size={12} /></button>
          </li>
        {/each}
        {#each files as file (file.path)}
          <li class="chip">
            <Icon name="paperclip" size={13} />
            <span class="chip-name" title={file.path}>{file.name}</span>
            <span class="chip-size">{formatSize(file.size)}</span>
            <button type="button" class="chip-x" aria-label={`${tr("Remove", "Quitar")} ${file.name}`} disabled={sending} onclick={() => (files = files.filter((f) => f.path !== file.path))}><Icon name="x" size={12} /></button>
          </li>
        {/each}
      </ul>
    {/if}
    {#if overLimit}
      <p class="note warn"><Icon name="alert" size={14} /> {tr(`Attachments total ${formatSize(attachmentBytes)}; the limit is 25 MB. Remove some files to send.`, `Los archivos adjuntos suman ${formatSize(attachmentBytes)}; el límite es 25 MB. Quita algunos archivos para enviar.`)}</p>
    {/if}
    {#if error}
      <div class="alert" role="alert"><Icon name="alert" /> <span>{error}</span></div>
    {/if}

    {#if pending}
      <p class="note" role="status">{tr("Sending in 5 seconds. Undo or close to cancel and keep editing.", "Se enviará en 5 segundos. Deshaz el envío o cierra para cancelarlo y seguir editando.")}</p>
    {/if}
    <footer>
      {#if pending}<button class="btn" type="button" onclick={() => delayedSend.cancel()}>{tr("Undo send", "Deshacer envío")}</button>{/if}
      <button class="btn primary" type="submit" disabled={sending || !editorReady || overLimit}>
        {#if pending}{tr("Waiting…", "Esperando…")}{:else if sending}<span class="spinner"></span> {tr("Sending…", "Enviando…")}{:else}<Icon name="sent" size={15} /> {tr("Send", "Enviar")}{/if}
      </button>
      <span class="hint"><kbd>Ctrl</kbd> + <kbd>Enter</kbd></span>
      <button class="btn quiet" type="button" onclick={attach} disabled={sending} title={tr("Attach files", "Adjuntar archivos")}><Icon name="paperclip" size={15} /> {tr("Attach", "Adjuntar")}</button>
      <span class="grow"></span>
      <button class="btn quiet" type="button" onclick={requestClose} disabled={sending}>{tr("Discard", "Descartar")}</button>
    </footer>

    {#if dragging}
      <div class="drop" aria-hidden="true"><Icon name="paperclip" size={20} /> {tr("Drop files to attach", "Suelta archivos para adjuntarlos")}</div>
    {/if}
  </form>
</Modal>

{#if confirmDiscard}
  <ConfirmDialog
    title={tr("Discard this message?", "¿Descartar este mensaje?")}
    message={tr("Your changes will be lost. Mindy does not save drafts locally.", "Se perderán tus cambios. Mindy no guarda borradores localmente.")}
    confirmLabel={tr("Discard", "Descartar")}
    danger
    onconfirm={() => {
      confirmDiscard = false;
      close();
    }}
    oncancel={() => (confirmDiscard = false)}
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
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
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
</style>
