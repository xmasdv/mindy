<script lang="ts">
  import { Editor } from "@tiptap/core";
  import Image from "@tiptap/extension-image";
  import StarterKit from "@tiptap/starter-kit";
  import { onMount, untrack } from "svelte";
  import { QuotedOriginal, SignatureBlock, sanitizePastedHtml } from "$lib/editor/extensions";

  interface Props {
    /** Initial HTML. Later changes are not pushed into the editor. */
    content: string;
    label: string;
    disabled?: boolean;
    /** Allow `https` images (pasted into signatures); pasted remote images are dropped otherwise. */
    remoteImages?: boolean;
    /** Largest inline image the toolbar accepts, in bytes. */
    maxImageBytes?: number;
    onchange?: (html: string) => void;
    onready?: (editor: Editor) => void;
  }
  let {
    content,
    label,
    disabled = false,
    remoteImages = false,
    maxImageBytes = 1_500_000,
    onchange,
    onready,
  }: Props = $props();

  let host: HTMLDivElement;
  let editor = $state.raw<Editor | null>(null);
  // Bumped on every editor transaction so toolbar states re-render.
  let version = $state(0);
  let linkOpen = $state(false);
  let linkUrl = $state("");
  let linkError = $state<string | null>(null);
  let linkInput = $state<HTMLInputElement>();
  let imageError = $state<string | null>(null);
  let imageInput: HTMLInputElement;

  onMount(() => {
    const ed = new Editor({
      element: host,
      content: untrack(() => content),
      extensions: [
        StarterKit.configure({
          heading: false,
          codeBlock: false,
          code: false,
          horizontalRule: false,
          link: {
            openOnClick: false,
            autolink: true,
            HTMLAttributes: { rel: "noopener noreferrer", target: null },
          },
        }),
        Image.configure({ allowBase64: true, inline: true }),
        SignatureBlock,
        QuotedOriginal,
      ],
      editorProps: {
        attributes: { class: "prose", role: "textbox", "aria-multiline": "true", "aria-label": untrack(() => label) },
        transformPastedHTML: (html) => sanitizePastedHtml(html, remoteImages),
      },
      onUpdate: ({ editor: e }) => onchange?.(e.getHTML()),
      onTransaction: () => {
        version++;
      },
    });
    editor = ed;
    onready?.(ed);
    return () => ed.destroy();
  });

  $effect(() => {
    editor?.setEditable(!disabled);
  });

  function active(name: string): boolean {
    void version;
    return !!editor?.isActive(name);
  }

  type Chain = ReturnType<Editor["chain"]>;

  function run(command: (chain: Chain) => Chain) {
    if (!editor || disabled) return;
    command(editor.chain().focus()).run();
  }

  function openLink() {
    if (!editor || disabled) return;
    linkUrl = (editor.getAttributes("link").href as string | undefined) ?? "";
    linkError = null;
    linkOpen = true;
    requestAnimationFrame(() => linkInput?.focus());
  }

  /** Returns a safe link target, or null when the text is not one. */
  function normalizeUrl(raw: string): string | null {
    const value = raw.trim();
    if (/^(https?:|mailto:)/i.test(value)) return value;
    if (/^[a-z][a-z0-9+.-]*:/i.test(value)) return null;
    if (/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(value)) return `mailto:${value}`;
    return /^\S+\.\S+$/.test(value) ? `https://${value}` : null;
  }

  function applyLink() {
    if (!editor) return;
    if (!linkUrl.trim()) {
      run((c) => c.extendMarkRange("link").unsetLink());
      linkOpen = false;
      return;
    }
    const href = normalizeUrl(linkUrl);
    if (!href) {
      linkError = "Enter a web address or an email address.";
      return;
    }
    if (editor.state.selection.empty && !editor.isActive("link")) {
      run((c) => c.insertContent({ type: "text", text: linkUrl.trim(), marks: [{ type: "link", attrs: { href } }] }));
    } else {
      run((c) => c.extendMarkRange("link").setLink({ href }));
    }
    linkOpen = false;
  }

  function removeLink() {
    run((c) => c.extendMarkRange("link").unsetLink());
    linkOpen = false;
  }

  function pickImage(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    imageError = null;
    if (!file || !editor) return;
    if (!file.type.startsWith("image/")) {
      imageError = "Choose an image file.";
      return;
    }
    if (file.size > maxImageBytes) {
      imageError = `Image is too large (limit ${Math.round(maxImageBytes / 1000)} KB).`;
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      const src = reader.result;
      if (typeof src === "string") run((c) => c.setImage({ src, alt: file.name }));
    };
    reader.readAsDataURL(file);
  }

  function onLinkKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      linkOpen = false;
      editor?.commands.focus();
    }
    // Enter applies the link; it must neither submit the composer nor reach its Ctrl+Enter send.
    if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      applyLink();
    }
  }

  const ICONS = {
    link: "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1",
    bullets: "M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01",
    numbers: "M10 6h10M10 12h10M10 18h10M4 5l1.5-1v4M4 14h3l-3 3.5h3",
    quote: "M5 8h4v4H5zM5 12c0 3 1 4 3 5M14 8h4v4h-4zM14 12c0 3 1 4 3 5",
    clear: "M5 5h14M12 5v6M8 19l8-8M16 19 8 11",
    image: "M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M9 9h.01",
  } as const;
</script>

{#snippet glyph(name: keyof typeof ICONS)}
  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d={ICONS[name]} />
  </svg>
{/snippet}

<div class="editor" class:disabled>
  <div class="toolbar" role="toolbar" aria-label="Formatting">
    <button type="button" class="icon-btn" class:active={active("bold")} aria-pressed={active("bold")} title="Bold (Ctrl+B)" aria-label="Bold" {disabled} onclick={() => run((c) => c.toggleBold())}><b>B</b></button>
    <button type="button" class="icon-btn" class:active={active("italic")} aria-pressed={active("italic")} title="Italic (Ctrl+I)" aria-label="Italic" {disabled} onclick={() => run((c) => c.toggleItalic())}><i>I</i></button>
    <button type="button" class="icon-btn" class:active={active("underline")} aria-pressed={active("underline")} title="Underline (Ctrl+U)" aria-label="Underline" {disabled} onclick={() => run((c) => c.toggleUnderline())}><u>U</u></button>
    <button type="button" class="icon-btn" class:active={active("link")} aria-pressed={active("link")} title="Link" aria-label="Link" {disabled} onclick={openLink}>{@render glyph("link")}</button>
    <span class="sep" aria-hidden="true"></span>
    <button type="button" class="icon-btn" class:active={active("bulletList")} aria-pressed={active("bulletList")} title="Bulleted list" aria-label="Bulleted list" {disabled} onclick={() => run((c) => c.toggleBulletList())}>{@render glyph("bullets")}</button>
    <button type="button" class="icon-btn" class:active={active("orderedList")} aria-pressed={active("orderedList")} title="Numbered list" aria-label="Numbered list" {disabled} onclick={() => run((c) => c.toggleOrderedList())}>{@render glyph("numbers")}</button>
    <button type="button" class="icon-btn" class:active={active("blockquote")} aria-pressed={active("blockquote")} title="Quote" aria-label="Quote" {disabled} onclick={() => run((c) => c.toggleBlockquote())}>{@render glyph("quote")}</button>
    <span class="sep" aria-hidden="true"></span>
    <button type="button" class="icon-btn" title="Insert image" aria-label="Insert image" {disabled} onclick={() => imageInput.click()}>{@render glyph("image")}</button>
    <button type="button" class="icon-btn" title="Clear formatting" aria-label="Clear formatting" {disabled} onclick={() => run((c) => c.clearNodes().unsetAllMarks())}>{@render glyph("clear")}</button>
    <input bind:this={imageInput} class="sr-only" type="file" accept="image/*" tabindex="-1" aria-hidden="true" onchange={pickImage} />
  </div>

  {#if linkOpen}
    <!-- A div, not a form: the editor lives inside the composer's form. -->
    <div class="link-bar" role="group" aria-label="Link">
      <input bind:this={linkInput} class="input" bind:value={linkUrl} placeholder="https://example.com" aria-label="Link address" spellcheck="false" autocomplete="off" onkeydown={onLinkKeydown} />
      <button class="btn primary" type="button" onclick={applyLink}>Apply</button>
      <button class="btn quiet" type="button" onclick={removeLink}>Remove link</button>
      {#if linkError}<span class="err" role="alert">{linkError}</span>{/if}
    </div>
  {/if}
  {#if imageError}<p class="err pad" role="alert">{imageError}</p>{/if}

  <div class="surface" bind:this={host}></div>
</div>

<style>
  .editor {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  .toolbar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 2px;
    padding: 4px var(--space-4);
    border-top: 1px solid var(--border-subtle);
    border-bottom: 1px solid var(--border-subtle);
    background: var(--surface-subtle);
  }
  .toolbar .icon-btn {
    width: 28px;
    height: 28px;
    font-size: var(--text-md);
  }
  .sep {
    width: 1px;
    height: 16px;
    margin: 0 4px;
    background: var(--border-default);
  }
  .link-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-4);
    border-bottom: 1px solid var(--border-subtle);
  }
  .link-bar .input {
    flex: 1;
    min-width: 200px;
  }
  .err {
    color: #b42318;
    font-size: var(--text-sm);
  }
  .pad {
    margin: 4px var(--space-4) 0;
  }
  .surface {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    cursor: text;
  }
  .disabled .surface {
    opacity: 0.7;
  }
  .surface :global(.prose) {
    min-height: 100%;
    padding: var(--space-4) var(--space-5);
    outline: none;
    color: var(--text-primary);
    font-family: var(--font-ui);
    font-size: 14px;
    line-height: 1.55;
    overflow-wrap: anywhere;
  }
  .surface :global(.prose p) {
    margin: 0 0 0.6em;
  }
  .surface :global(.prose a) {
    color: var(--text-link);
    text-decoration: underline;
  }
  .surface :global(.prose blockquote) {
    margin: 0.4em 0;
    padding-left: var(--space-3);
    border-left: 3px solid var(--border-default);
    color: var(--text-secondary);
  }
  .surface :global(.prose ul),
  .surface :global(.prose ol) {
    margin: 0 0 0.6em;
    padding-left: 1.5em;
  }
  .surface :global(.prose img) {
    max-width: 100%;
    height: auto;
  }
  .surface :global(.prose [data-mindy-signature]) {
    margin-top: var(--space-2);
  }
</style>
