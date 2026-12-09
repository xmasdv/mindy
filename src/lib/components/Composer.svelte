<script lang="ts">
  import { errorMessage } from "$lib/api";
  import { invalidRecipients, parseAddressList, type ComposeDraft } from "$lib/format";
  import { mail } from "$lib/store.svelte";
  import { untrack } from "svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { draft: initial }: { draft: ComposeDraft } = $props();

  // Local editable copy; the initial snapshot decides "dirty".
  const start = untrack(() => $state.snapshot(initial)) as ComposeDraft;
  let draft = $state<ComposeDraft>({ ...start, references: [...start.references] });
  let showCcBcc = $state(!!(start.cc || start.bcc));
  let sending = $state(false);
  let error = $state<string | null>(null);
  let confirmDiscard = $state(false);
  let bodyEl: HTMLTextAreaElement;
  let toEl: HTMLInputElement;

  const TITLES = { new: "New message", reply: "Reply", replyAll: "Reply all", forward: "Forward" } as const;

  const dirty = $derived(
    draft.to !== start.to ||
      draft.cc !== start.cc ||
      draft.bcc !== start.bcc ||
      draft.subject !== start.subject ||
      draft.body !== start.body,
  );

  $effect(() => {
    // After the dialog opens: replies start in the body (before the quote); others in To.
    const frame = requestAnimationFrame(() => {
      if (start.mode === "reply" || start.mode === "replyAll") {
        bodyEl.focus();
        bodyEl.setSelectionRange(0, 0);
        bodyEl.scrollTop = 0;
      } else {
        toEl.focus();
      }
    });
    return () => cancelAnimationFrame(frame);
  });

  function close() {
    mail.compose = null;
  }

  function requestClose() {
    if (sending) return;
    if (dirty) confirmDiscard = true;
    else close();
  }

  async function send() {
    if (sending) return;
    error = null;
    const to = parseAddressList(draft.to);
    const cc = parseAddressList(draft.cc);
    const bcc = parseAddressList(draft.bcc);
    if (!to.length && !cc.length && !bcc.length) {
      error = "Add at least one recipient.";
      toEl.focus();
      return;
    }
    const invalid = [...invalidRecipients(draft.to), ...invalidRecipients(draft.cc), ...invalidRecipients(draft.bcc)];
    if (invalid.length) {
      error = `Check ${invalid.length === 1 ? "this address" : "these addresses"}: ${invalid.join(", ")}`;
      return;
    }
    if (!to.length) {
      error = "Add at least one recipient in To.";
      toEl.focus();
      return;
    }
    sending = true;
    try {
      await mail.send($state.snapshot(draft) as ComposeDraft, { to, cc, bcc });
      close();
    } catch (e) {
      error = errorMessage(e);
    } finally {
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

<Modal label={TITLES[draft.mode]} width="720px" onrequestclose={requestClose}>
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
      <h2>{TITLES[draft.mode]}</h2>
      <button class="icon-btn" type="button" aria-label="Close" onclick={requestClose} disabled={sending}><Icon name="x" /></button>
    </header>

    <div class="fields">
      {#if mail.accounts.length > 1}
        <label class="row">
          <span>From</span>
          <select class="bare" bind:value={draft.accountId} disabled={sending || draft.mode !== "new"}>
            {#each mail.accounts as a (a.id)}
              <option value={a.id}>{a.displayName ? `${a.displayName} <${a.email}>` : a.email}</option>
            {/each}
          </select>
        </label>
      {/if}
      <label class="row">
        <span>To</span>
        <input bind:this={toEl} class="bare" bind:value={draft.to} spellcheck="false" autocomplete="off" placeholder="name@example.com, …" disabled={sending} />
        {#if !showCcBcc}
          <button class="cc-toggle" type="button" onclick={() => (showCcBcc = true)}>Cc Bcc</button>
        {/if}
      </label>
      {#if showCcBcc}
        <label class="row">
          <span>Cc</span>
          <input class="bare" bind:value={draft.cc} spellcheck="false" autocomplete="off" disabled={sending} />
        </label>
        <label class="row">
          <span>Bcc</span>
          <input class="bare" bind:value={draft.bcc} spellcheck="false" autocomplete="off" disabled={sending} />
        </label>
      {/if}
      <label class="row">
        <span>Subject</span>
        <input class="bare subject" bind:value={draft.subject} disabled={sending} />
      </label>
    </div>

    <textarea bind:this={bodyEl} class="body" bind:value={draft.body} aria-label="Message body" disabled={sending}></textarea>

    {#if draft.droppedAttachments}
      <p class="note">
        <Icon name="paperclip" size={14} />
        {draft.droppedAttachments} original {draft.droppedAttachments === 1 ? "attachment is" : "attachments are"} not included in this forward.
      </p>
    {/if}
    {#if error}
      <div class="alert" role="alert"><Icon name="alert" /> <span>{error}</span></div>
    {/if}

    <footer>
      <button class="btn primary" type="submit" disabled={sending}>
        {#if sending}<span class="spinner"></span> Sending…{:else}<Icon name="sent" size={15} /> Send{/if}
      </button>
      <span class="hint"><kbd>Ctrl</kbd> + <kbd>Enter</kbd></span>
      <span class="grow"></span>
      <button class="btn quiet" type="button" onclick={requestClose} disabled={sending}>Discard</button>
    </footer>
  </form>
</Modal>

{#if confirmDiscard}
  <ConfirmDialog
    title="Discard this message?"
    message="Your changes will be lost. Mindy does not save drafts locally."
    confirmLabel="Discard"
    danger
    onconfirm={() => {
      confirmDiscard = false;
      close();
    }}
    oncancel={() => (confirmDiscard = false)}
  />
{/if}

<style>
  .composer {
    display: flex;
    flex-direction: column;
    height: min(680px, calc(100vh - 48px));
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
  .body {
    flex: 1;
    min-height: 160px;
    margin: 0;
    padding: var(--space-4) var(--space-5);
    border: 0;
    outline: none;
    resize: none;
    background: transparent;
    color: var(--text-primary);
    font-family: var(--font-ui);
    font-size: 14px;
    line-height: 1.55;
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
