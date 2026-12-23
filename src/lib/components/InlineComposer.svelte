<script lang="ts">
  import { api } from "#lib/api";
  import { t } from "#lib/i18n";
  import { mail } from "#lib/store.svelte";
  import { addressLabel, formatFullDate, type ComposeDraft } from "#lib/format";
  import { ComposeController } from "#lib/compose-controller.svelte";
  import { hasQuotedOriginal, removeQuotedOriginal } from "#lib/editor/extensions";
  import { onMount, untrack } from "svelte";
  import ComposerDialogs from "./ComposerDialogs.svelte";
  import ComposerDrop from "./ComposerDrop.svelte";
  import ComposerNotices from "./ComposerNotices.svelte";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import MessageFrame from "./MessageFrame.svelte";
  import RecipientChips from "./RecipientChips.svelte";
  import RichTextEditor from "./RichTextEditor.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";

  // The reply written in the reader, below the message header; its command bar takes the reader's toolbar slot.
  let { draft, cmdTarget = null }: { draft: ComposeDraft; cmdTarget?: HTMLElement | null } = $props();
  const c = untrack(() => new ComposeController(draft, true));
  onMount(() => c.mount());

  // While this composer is open, a contact card can add its address to To ("Agregar al mensaje").
  $effect(() => {
    mail.composer.setRecipientAdder((address) => {
      const present = c.draft.to.split(",").map((part) => part.trim().toLowerCase());
      if (!present.includes(address.trim().toLowerCase())) c.draft.to = [c.draft.to.trim(), address].filter(Boolean).join(", ");
    });
    return () => mail.composer.setRecipientAdder(null);
  });

  let showFormat = $state(false);
  let showOriginal = $state(false);
  let editQuote = $state(false);
  let menu = $state<{ x: number; y: number; label: string; items: MenuItem[] } | null>(null);

  const hasQuote = $derived.by(() => {
    void c.editorHtml;
    return hasQuotedOriginal(c.editor);
  });

  function onSubjectKeydown(event: KeyboardEvent) {
    if (event.key === "Tab" && !event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey && c.editor) {
      event.preventDefault();
      c.editor.commands.focus();
      // TipTap defers its own focus to the next frame: focus the body now so typing right after Tab lands there.
      (c.editor.view.dom as HTMLElement | undefined)?.focus();
    }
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

  function signatureItems(): MenuItem[] {
    const none: MenuItem = { label: t("compose.noSignature"), icon: c.signatureId === "" ? "check" : undefined, run: () => c.chooseSignature("") };
    return [none, ...mail.prefs.signatures.map((s): MenuItem => ({ label: s.name, icon: c.signatureId === s.id ? "check" : undefined, run: () => c.chooseSignature(s.id) }))];
  }

  function moreItems(): MenuItem[] {
    return [
      { label: t("compose.inline.openInWindow"), icon: "compose", run: () => void c.popOut() },
      { label: c.showCc ? t("compose.inline.hideCc") : t("compose.inline.showCc"), run: () => c.toggleCc() },
      { label: c.showBcc ? t("compose.inline.hideBcc") : t("compose.inline.showBcc"), run: () => c.toggleBcc() },
    ];
  }

  /** Plain-text excerpt of the original message, for the collapsed view. */
  const original = $derived.by(() => {
    const detail = mail.reader.detail;
    if (!detail) return null;
    let text = detail.text?.trim() ?? "";
    if (!text && detail.html.trim()) text = (new DOMParser().parseFromString(detail.html, "text/html").body.textContent ?? "").trim();
    return {
      sender: addressLabel(detail.from[0]) || t("common.unknownSender"),
      date: formatFullDate(detail.date),
      subject: detail.subject,
      html: detail.html.trim() ? detail.html : "",
      text,
    };
  });
</script>

<div class="inline-composer" role="region" aria-label={c.titles[c.draft.mode]}>
  {#if cmdTarget}
    <!-- svelte-ignore a11y_interactive_supports_focus, a11y_no_noninteractive_element_interactions -- the toolbar only forwards the composer's shortcut keys (onkeydown) and is itself a labelled toolbar -->
    <div class="cmdbar" role="toolbar" aria-label={t("compose.inline.commands")} use:portal={cmdTarget} onkeydown={(e) => c.handleKeydown(e)}>
      <button class="cmd primary" type="button" onclick={() => void c.send()} disabled={!c.editorReady || c.overLimit}>
        <Icon name="sent" size={16} /> {t("compose.send")}
      </button>
      <span class="sep" aria-hidden="true"></span>
      <button class="cmd" type="button" onclick={() => c.attach()} title={t("compose.attachTitle")}><Icon name="paperclip" size={16} /> <span class="lbl">{t("compose.attach")}</span></button>
      <button class="cmd" type="button" aria-haspopup="menu" onclick={(e) => openMenu(e, t("compose.signature"), signatureItems())} disabled={!c.editorReady} title={t("compose.signature")}><Icon name="compose" size={16} /> <span class="lbl">{t("compose.signature")}</span> <Icon name="chevronDown" size={12} /></button>
      <button class={["cmd", showFormat && "on"]} type="button" aria-pressed={showFormat} onclick={() => (showFormat = !showFormat)} title={t("editor.formatting")}><span class="aa" aria-hidden="true">Aa</span> <span class="lbl">{t("compose.inline.format")}</span></button>
      <button class="cmd icon" type="button" aria-haspopup="menu" aria-label={t("common.moreActions")} title={t("common.moreActions")} onclick={(e) => openMenu(e, t("common.moreActions"), moreItems())} disabled={c.closing}><Icon name="more" size={16} /></button>
      <span class="grow"></span>
      <span class="draft-status" role="status" aria-live="polite">
        {#if c.draftStatus === "saving"}{t("compose.savingDraft")}
        {:else if c.draftStatus === "saved"}{t("compose.draftSaved")}
        {:else if c.draftStatus === "error"}<span class="warn">{t("compose.draftNotSaved")} {c.draftError}</span>{/if}
      </span>
      <button class="cmd danger" type="button" onclick={() => (c.confirm = "discard")} disabled={c.closing}><Icon name="trash" size={16} /> <span class="lbl">{t("common.discard")}</span></button>
    </div>
  {/if}

  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- the panel form only catches the composer's shortcut keys that bubble up from its fields -->
  <form class="panel" onsubmit={(e) => { e.preventDefault(); void c.send(); }} onkeydown={(e) => c.handleKeydown(e)}>
    <input class="subject-line" bind:value={c.draft.subject} aria-label={t("compose.forward.subject")} onkeydown={onSubjectKeydown} />
    {#if c.senderShown}
      <div class="rl from">
        <span class="lbl-f">{t("compose.forward.from")}:</span>
        <ThemedSelect label={t("compose.forward.from")} value={c.senderKey} options={c.senders} disabled={c.identityState.loading} onchange={(v) => c.chooseSender(v)} />
      </div>
    {/if}
    {#if c.identityState.error}<div class="alert" role="alert">{t("compose.identitiesError")} {c.identityState.error}</div>{/if}
    <div class="rl">
      <span class="lbl-f">{t("compose.forward.to")}</span>
      <RecipientChips label={t("compose.forward.to")} id="to" bind:input={c.toEl} bind:value={c.draft.to} memory={mail.accounts.recipientMemory} accountId={c.draft.accountId} />
      <button class="lnk" type="button" aria-pressed={c.showBcc} onclick={() => c.toggleBcc()}>{t("compose.bcc")}</button>
    </div>
    {#if c.showCc}
      <div class="rl">
        <span class="lbl-f">Cc</span>
        <RecipientChips label="Cc" id="cc" bind:value={c.draft.cc} memory={mail.accounts.recipientMemory} accountId={c.draft.accountId} />
      </div>
    {/if}
    {#if c.showBcc}
      <div class="rl">
        <span class="lbl-f">{t("compose.bcc")}</span>
        <RecipientChips label={t("compose.bcc")} id="bcc" bind:value={c.draft.bcc} memory={mail.accounts.recipientMemory} accountId={c.draft.accountId} />
      </div>
    {/if}

    {#if c.editorReady}
      <RichTextEditor flush hideQuote={!editQuote} showToolbar={showFormat} content={c.initialContent} label={t("compose.bodyLabel")} pickImage={api.pickInlineImage} resolveSignature={(id) => mail.prefs.signatures.find((s) => s.id === id)?.html ?? null} onchange={(html) => (c.editorHtml = html)} onready={(ed) => c.handleEditorReady(ed)} />
      {#if editQuote && hasQuote}
        <div class="orig-actions">
          <button class="lnk" type="button" onclick={() => { removeQuotedOriginal(c.editor); c.editor?.commands.focus(); }}>{t("compose.inline.removeOriginal")}</button>
        </div>
      {/if}
    {:else}
      <div class="body-loading" aria-busy="true"></div>
    {/if}

    <ComposerNotices {c} inline />

    {#if original && (!c.editorReady || hasQuote) && !editQuote}
      <section class="orig" aria-label={t("compose.inline.originalRegion")}>
        <div class="divider"><span>{t("compose.inline.originalFrom", { sender: original.sender })}</span></div>
        <div class="orig-meta">{original.date}{original.subject ? ` · ${original.subject}` : ""}</div>
        {#if showOriginal}
          <div class="orig-full">
            {#if original.html}
              <MessageFrame html={original.html} title={t("compose.inline.originalTitle", { subject: original.subject })} />
            {:else}
              <pre class="orig-text">{original.text}</pre>
            {/if}
          </div>
        {:else}
          <div class="clamp">{original.text}</div>
        {/if}
        <div class="orig-actions">
          <button class="lnk" type="button" aria-expanded={showOriginal} onclick={() => (showOriginal = !showOriginal)}>{showOriginal ? t("common.showLess") : t("compose.inline.showAll")}</button>
          <button class="lnk" type="button" onclick={() => { editQuote = true; c.editor?.commands.focus(); }}>{t("compose.inline.editOriginal")}</button>
          <button class="lnk" type="button" onclick={() => { removeQuotedOriginal(c.editor); c.editor?.commands.focus(); }}>{t("compose.inline.removeOriginal")}</button>
        </div>
      </section>
    {/if}

    <ComposerDrop {c} />
  </form>
  {#if menu}
    <Menu x={menu.x} y={menu.y} label={menu.label} items={menu.items} onclose={() => (menu = null)} />
  {/if}
</div>

<ComposerDialogs {c} />

<style>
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
  .orig-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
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
  /* The panel's own alert is flush with its edges, like its notes. */
  .panel .alert {
    margin-left: 0;
    margin-right: 0;
  }
</style>
