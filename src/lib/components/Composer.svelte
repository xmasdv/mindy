<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { mail } from "#lib/store.svelte";
  import { ComposeController } from "#lib/compose-controller.svelte";
  import type { ComposeDraft } from "#lib/format";
  import { onMount, untrack } from "svelte";
  import ComposerDialogs from "./ComposerDialogs.svelte";
  import ComposerDrop from "./ComposerDrop.svelte";
  import ComposerNotices from "./ComposerNotices.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import RecipientInput from "./RecipientInput.svelte";
  import RichTextEditor from "./RichTextEditor.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";

  // The modal composer: a dialog over the page that keeps its own undo for the send.
  const uid = $props.id();
  let { draft }: { draft: ComposeDraft } = $props();
  const c = untrack(() => new ComposeController(draft, false));
  onMount(() => c.mount());
</script>

{#if c.active}
  <Modal labelledby="{uid}-title" width="760px" onrequestclose={() => c.requestClose()}>
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- the form only catches Ctrl+Enter and Escape that bubble up from its fields (no pointer action) -->
    <form class="composer" onsubmit={(e) => { e.preventDefault(); void c.send(); }} onkeydown={(e) => c.handleKeydown(e)}>
      <header>
        <h2 id="{uid}-title">{c.titles[c.draft.mode]}</h2>
        <span class="grow"></span>
        <button class="icon-btn" type="button" aria-label={tr("Close", "Cerrar")} onclick={() => c.requestClose()} disabled={(c.sending && !c.pending) || c.closing}><Icon name="x" /></button>
      </header>

      <div class="fields">
        {#if c.senderShown}
          <!-- One list: the account and, when it has several, its sender identities. -->
          <div class="row">
            <span>{tr("From", "De")}</span>
            <ThemedSelect label={tr("From", "De")} value={c.senderKey} options={c.senders} disabled={c.sending || c.identityState.loading} onchange={(v) => c.chooseSender(v)} />
          </div>
        {/if}
        {#if c.identityState.error}<div class="alert" role="alert">{tr("Could not load identities:", "No se pudieron cargar las identidades:")} {c.identityState.error}</div>{/if}
        <div class="row">
          <span>{tr("To", "Para")}</span>
          <RecipientInput label={tr("To", "Para")} id="to" bind:input={c.toEl} bind:value={c.draft.to} memory={mail.accounts.recipientMemory} accountId={c.draft.accountId} placeholder="name@example.com, …" disabled={c.sending} />
          {#if !c.showCcBcc}
            <button class="cc-toggle" type="button" onclick={() => (c.showCcBcc = true)}>{tr("Cc Bcc", "Cc Cco")}</button>
          {/if}
        </div>
        {#if c.showCcBcc}
          <div class="row">
            <span>Cc</span>
            <RecipientInput label="Cc" id="cc" bind:value={c.draft.cc} memory={mail.accounts.recipientMemory} accountId={c.draft.accountId} disabled={c.sending} />
          </div>
          <div class="row">
            <span>{tr("Bcc", "Cco")}</span>
            <RecipientInput label={tr("Bcc", "Cco")} id="bcc" bind:value={c.draft.bcc} memory={mail.accounts.recipientMemory} accountId={c.draft.accountId} disabled={c.sending} />
          </div>
        {/if}
        <label class="row">
          <span>{tr("Subject", "Asunto")}</span>
          <input class="bare subject" bind:value={c.draft.subject} disabled={c.sending} />
        </label>
        {#if mail.prefs.signatures.length}
          <div class="row">
            <span>{tr("Signature", "Firma")}</span>
            <ThemedSelect label={tr("Signature", "Firma")} value={c.signatureId} options={[{ value: "", label: tr("No signature", "Sin firma") }, ...mail.prefs.signatures.map((s) => ({ value: s.id, label: s.name }))]} disabled={c.sending || !c.editorReady} onchange={(v) => c.chooseSignature(v)} />
          </div>
        {/if}
      </div>

      {#if c.editorReady}
        <div class="editor-wrap">
          <RichTextEditor content={c.initialContent} label={tr("Message body", "Cuerpo del mensaje")} disabled={c.sending} onchange={(html) => (c.editorHtml = html)} onready={(ed) => c.handleEditorReady(ed)}>
            {#snippet extra()}
              <button class="attach" type="button" onclick={() => c.attach()} disabled={c.sending} title={tr("Attach files", "Adjuntar archivos")}><Icon name="paperclip" size={15} /> {tr("Attach", "Adjuntar")}</button>
            {/snippet}
          </RichTextEditor>
        </div>
      {:else}
        <div class="body-loading" aria-busy="true"></div>
      {/if}

      <ComposerNotices {c} />

      {#if c.pending}
        <!-- A modal makes the page (and its toasts) inert, so it keeps its own undo. -->
        <p class="note" role="status">{tr("Sending in 5 seconds. Undo to cancel and keep editing.", "Se enviará en 5 segundos. Deshaz el envío para cancelarlo y seguir editando.")}</p>
      {/if}
      <footer>
        <button class="btn primary" type="submit" disabled={c.sending || !c.editorReady || c.overLimit}>
          {#if c.preparing}<span class="spinner"></span> {tr("Saving draft…", "Guardando borrador…")}{:else if c.pending}{tr("Waiting…", "Esperando…")}{:else if c.sending}<span class="spinner"></span> {tr("Sending…", "Enviando…")}{:else}<Icon name="sent" size={15} /> {tr("Send", "Enviar")}{/if}
        </button>
        <button class="btn quiet" type="button" onclick={() => (c.confirm = "discard")} disabled={c.sending || c.closing}>{tr("Discard", "Descartar")}</button>
        {#if c.pending}<button class="btn" type="button" onclick={() => c.cancelSend()}>{tr("Undo send", "Deshacer envío")}</button>{/if}
        <span class="hint"><kbd>Ctrl</kbd> + <kbd>Enter</kbd></span>
        <span class="grow"></span>
        <span class="draft-status" role="status" aria-live="polite">
          {#if c.draftStatus === "saving"}{tr("Saving draft…", "Guardando borrador…")}
          {:else if c.draftStatus === "saved"}{tr("Draft saved", "Borrador guardado")}
          {:else if c.draftStatus === "error"}<span class="warn">{tr("Draft not saved:", "No se guardó el borrador:")} {c.draftError}</span>{/if}
        </span>
      </footer>

      <ComposerDrop {c} />
    </form>
  </Modal>
{/if}

<ComposerDialogs {c} />

<style>
  .composer {
    position: relative;
    display: flex;
    flex-direction: column;
    height: min(720px, calc(100vh - 48px));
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
