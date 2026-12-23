<script lang="ts">
  import type { Snippet } from "svelte";
  import { api } from "#lib/api";
  import { t } from "#lib/i18n";
  import { mail } from "#lib/store.svelte";
  import type { ComposeController } from "#lib/compose-controller.svelte";
  import { hasQuotedOriginal, removeQuotedOriginal } from "#lib/editor/extensions";
  import ComposerDrop from "./ComposerDrop.svelte";
  import ComposerNotices from "./ComposerNotices.svelte";
  import Icon from "./Icon.svelte";
  import RecipientInput from "./RecipientInput.svelte";
  import RichTextEditor from "./RichTextEditor.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";

  let { c, titleId, windowMode = false, header }: { c: ComposeController; titleId: string; windowMode?: boolean; header?: Snippet } = $props();
  const hasQuote = $derived.by(() => {
    void c.editorHtml;
    return hasQuotedOriginal(c.editor);
  });
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -- the form only catches Ctrl+Enter and Escape that bubble up from its fields (no pointer action) -->
<form class={["composer", windowMode && "window"]} onsubmit={(e) => { e.preventDefault(); void c.send(); }} onkeydown={(e) => c.handleKeydown(e)}>
  {#if header}
    {@render header()}
  {:else}
    <header data-tauri-drag-region={windowMode ? "" : undefined}>
      <h2 id={titleId} data-tauri-drag-region={windowMode ? "" : undefined}>{c.titles[c.draft.mode]}</h2>
      <span class="grow" data-tauri-drag-region={windowMode ? "" : undefined}></span>
      {#if !windowMode}
        <button class="icon-btn" type="button" aria-label={t("common.close")} onclick={() => c.requestClose()} disabled={c.closing}><Icon name="x" /></button>
      {/if}
    </header>
  {/if}

  <div class="fields">
    {#if c.senderShown}
      <!-- One list: the account and, when it has several, its sender identities. -->
      <div class="row">
        <span>{t("compose.forward.from")}</span>
        <ThemedSelect label={t("compose.forward.from")} value={c.senderKey} options={c.senders} disabled={c.identityState.loading} onchange={(v) => c.chooseSender(v)} />
      </div>
    {/if}
    {#if c.identityState.error}<div class="alert" role="alert">{t("compose.identitiesError")} {c.identityState.error}</div>{/if}
    <div class="row">
      <span>{t("compose.forward.to")}</span>
      <RecipientInput label={t("compose.forward.to")} id="to" bind:input={c.toEl} bind:value={c.draft.to} memory={mail.accounts.recipientMemory} accountId={c.draft.accountId} placeholder="name@example.com, …" />
      {#if !c.showCcBcc}
        <button class="cc-toggle" type="button" onclick={() => (c.showCcBcc = true)}>{t("compose.ccBcc")}</button>
      {/if}
    </div>
    {#if c.showCcBcc}
      <div class="row">
        <span>Cc</span>
        <RecipientInput label="Cc" id="cc" bind:value={c.draft.cc} memory={mail.accounts.recipientMemory} accountId={c.draft.accountId} />
      </div>
      <div class="row">
        <span>{t("compose.bcc")}</span>
        <RecipientInput label={t("compose.bcc")} id="bcc" bind:value={c.draft.bcc} memory={mail.accounts.recipientMemory} accountId={c.draft.accountId} />
      </div>
    {/if}
    <label class="row">
      <span>{t("compose.forward.subject")}</span>
      <input class="bare subject" bind:value={c.draft.subject} />
    </label>
  </div>

  {#if c.editorReady}
    <div class="editor-wrap">
      <RichTextEditor content={c.initialContent} label={t("compose.bodyLabel")} pickImage={api.pickInlineImage} resolveSignature={(id) => mail.prefs.signatures.find((s) => s.id === id)?.html ?? null} onchange={(html) => (c.editorHtml = html)} onready={(ed) => c.handleEditorReady(ed)}>
        {#snippet extra()}
          <button class="attach" type="button" tabindex={-1} onclick={() => c.attach()} title={t("compose.attachTitle")}><Icon name="paperclip" size={15} /> {t("compose.attach")}</button>
          {#if hasQuote}
            <button class="attach" type="button" tabindex={-1} onclick={() => { removeQuotedOriginal(c.editor); c.editor?.commands.focus(); }} title={t("compose.inline.removeOriginal")}><Icon name="trash" size={15} /> {t("compose.inline.removeOriginal")}</button>
          {/if}
        {/snippet}
      </RichTextEditor>
    </div>
  {:else}
    <div class="body-loading" aria-busy="true"></div>
  {/if}

  <ComposerNotices {c} />

  <footer>
    <button class="btn primary" type="submit" disabled={!c.editorReady || c.overLimit}>
      <Icon name="sent" size={15} /> {t("compose.send")}
    </button>
    <button class="btn quiet" type="button" onclick={() => (c.confirm = "discard")} disabled={c.closing}>{t("common.discard")}</button>
    <span class="hint"><kbd>Ctrl</kbd> + <kbd>Enter</kbd></span>
    <span class="grow"></span>
    <span class="draft-status" role="status" aria-live="polite">
      {#if c.draftStatus === "saving"}{t("compose.savingDraft")}
      {:else if c.draftStatus === "saved"}{t("compose.draftSaved")}
      {:else if c.draftStatus === "error"}<span class="warn">{t("compose.draftNotSaved")} {c.draftError}</span>{/if}
    </span>
    <!-- In the footer, after the body: it no longer sits between Subject and the text on Tab. -->
    <span class="sig">
      <span class="sig-label" aria-hidden="true">{t("compose.signature")}</span>
      <ThemedSelect
        variant="field"
        label={t("compose.signature")}
        value={c.signatureId}
        options={[
          { value: "", label: t("compose.noSignature") },
          ...(mail.prefs.signatures.length
            ? mail.prefs.signatures.map((s) => ({ value: s.id, label: s.name }))
            : [{ value: "__none__", label: t("compose.noSignaturesSaved") }]),
        ]}
        disabled={!c.editorReady}
        onchange={(v) => { if (v !== "__none__") c.chooseSignature(v); }}
      />
    </span>
  </footer>

  <ComposerDrop {c} />
</form>

<style>
  .composer {
    position: relative;
    display: flex;
    flex-direction: column;
    height: min(720px, calc(100vh - var(--window-clip-bottom, 0px) - 48px));
  }
  .composer.window {
    height: calc(100vh - var(--window-clip-bottom, 0px));
    background: var(--surface-base);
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
  .composer.window header {
    padding-top: calc(var(--pane-inset, 0px) + var(--space-3));
    padding-inline-end: calc(var(--pane-inset, 0px) + 136px);
    min-height: calc(var(--pane-inset, 0px) + var(--space-3) + 32px + var(--space-2));
    box-sizing: border-box;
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
  .alert {
    margin: 0 var(--space-5) var(--space-2);
  }
  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--surface-subtle);
  }
  .grow {
    flex: 1;
  }
  .hint {
    white-space: nowrap;
  }
  .sig {
    flex: 0 1 200px;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 140px;
    max-width: 220px;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .sig-label {
    white-space: nowrap;
  }
  /* The select fills what the label leaves, never wider than the group. */
  .sig > :global(:last-child) {
    flex: 1;
    min-width: 0;
    width: auto;
  }
  .draft-status {
    flex-shrink: 1;
    min-width: 0;
    max-width: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  @media (max-width: 640px) {
    .hint {
      display: none;
    }
  }
</style>
