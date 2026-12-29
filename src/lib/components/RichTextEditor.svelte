<script lang="ts">
  import { api } from "#lib/api";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { t } from "#lib/i18n";
  import { userMessage } from "#lib/errors";
  import { Editor } from "@tiptap/core";
  import StarterKit from "@tiptap/starter-kit";
  import { onMount, untrack, type Snippet } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { QuotedOriginal, RawSignatureBlock, ResizableImage, SignatureBlock, blankClickSelection, insertSize, isImageBlockedInDoc, isSingleUnusableImageHtml, sanitizePastedHtml, wrapEditorGetHTML } from "#lib/editor/extensions";
  import { imageFitsBudget, looksLikeHtmlMarkup } from "#lib/signatures";

  type PreparedImage = { src: string; width?: number; height?: number; name?: string };

  interface Props {
    /** Initial HTML. Later changes are not pushed into the editor. */
    content: string;
    label: string;
    disabled?: boolean;
    /** Allow `https` images (pasted into signatures); pasted remote images are dropped otherwise. */
    remoteImages?: boolean;
    /** Largest inline image the toolbar accepts, in bytes. */
    maxImageBytes?: number;
    /** Largest width in pixels when optimizing pasted images (1600 for message bodies, 600 for signatures). */
    maxImageWidth?: number;
    /** When set, an image that would push the document's HTML past this many bytes is refused. */
    maxHtmlBytes?: number;
    /** Replaces the browser file input: returns an optimized image (data: URI) to insert, or null when cancelled. */
    pickImage?: () => Promise<PreparedImage | null>;
    /** Validates and optimizes pasted image bytes into a data: URI. */
    prepareImage?: (bytes: Uint8Array, name: string) => Promise<PreparedImage>;
    onchange?: (html: string) => void;
    onready?: (editor: Editor) => void;
    /** Called when plain-text clipboard content looks like raw HTML markup. */
    onHtmlTextPaste?: (html: string) => void;
    /** Extra toolbar controls, shown after the formatting buttons (attach). */
    extra?: Snippet;
    /** Show the formatting row (inline replies toggle it from their command bar). */
    showToolbar?: boolean;
    /** Flush with the page: grows with its content and never scrolls on its own. */
    flush?: boolean;
    /** Keep the quoted original in the document but do not show it (it is shown below the editor instead). */
    hideQuote?: boolean;
    /** Resolves a saved signature id to its sanitized HTML for atomic raw signature blocks. */
    resolveSignature?: (id: string) => string | null;
    /** Remote image URLs that failed to embed while editing a signature. */
    failedImages?: ReadonlySet<string>;
  }
  let {
    content,
    label,
    disabled = false,
    remoteImages = false,
    maxImageBytes = 1_500_000,
    maxImageWidth = 1600,
    maxHtmlBytes,
    pickImage: pickLocalImage,
    prepareImage: prepareClipboardImage,
    onchange,
    onready,
    onHtmlTextPaste,
    extra,
    showToolbar = true,
    flush = false,
    hideQuote = false,
    resolveSignature,
    failedImages,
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
  const originalSizes = new SvelteMap<string, { width: number; height: number }>();
  let toolbarEl = $state<HTMLDivElement>();
  let toolbarFocused = $state(false);
  let toolbarIndex = $state(0);

  function toolbarButtons(): HTMLButtonElement[] {
    if (!toolbarEl) return [];
    return [...toolbarEl.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
  }

  function syncToolbarTabindex() {
    if (!toolbarEl) return;
    const all = [...toolbarEl.querySelectorAll<HTMLButtonElement>("button")];
    const enabled = all.filter((b) => !b.disabled);
    if (enabled.length > 0 && toolbarIndex >= enabled.length) toolbarIndex = enabled.length - 1;
    const activeBtn = toolbarFocused ? enabled[toolbarIndex] : null;
    for (const btn of all) {
      btn.tabIndex = btn === activeBtn ? 0 : -1;
    }
  }

  $effect(() => {
    void showToolbar;
    void disabled;
    void editor;
    void toolbarEl;
    syncToolbarTabindex();
  });

  function focusToolbar() {
    const buttons = toolbarButtons();
    if (!buttons.length) return;
    toolbarIndex = Math.min(toolbarIndex, buttons.length - 1);
    toolbarFocused = true;
    syncToolbarTabindex();
    buttons[toolbarIndex]?.focus();
  }

  function onEditorKeydown(event: KeyboardEvent) {
    if (event.altKey && event.key === "F10" && !event.ctrlKey && !event.metaKey && !event.shiftKey) {
      if (showToolbar && !disabled) {
        event.preventDefault();
        event.stopPropagation();
        focusToolbar();
      }
    }
  }

  function onToolbarFocusIn(event: FocusEvent) {
    const target = event.target as HTMLElement | null;
    const buttons = toolbarButtons();
    const idx = target ? buttons.indexOf(target as HTMLButtonElement) : -1;
    if (idx !== -1) toolbarIndex = idx;
    toolbarFocused = true;
    syncToolbarTabindex();
  }

  function onToolbarFocusOut(event: FocusEvent) {
    const next = event.relatedTarget as Node | null;
    if (next && toolbarEl?.contains(next)) return;
    toolbarFocused = false;
    syncToolbarTabindex();
  }

  function onToolbarKeydown(event: KeyboardEvent) {
    const buttons = toolbarButtons();
    if (!buttons.length) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      toolbarFocused = false;
      syncToolbarTabindex();
      editor?.commands.focus();
      (editor?.view.dom as HTMLElement | undefined)?.focus();
      return;
    }
    const currentIdx = Math.max(0, buttons.indexOf(document.activeElement as HTMLButtonElement));
    let nextIdx: number | null = null;
    if (event.key === "ArrowRight") nextIdx = (currentIdx + 1) % buttons.length;
    else if (event.key === "ArrowLeft") nextIdx = (currentIdx - 1 + buttons.length) % buttons.length;
    else if (event.key === "Home") nextIdx = 0;
    else if (event.key === "End") nextIdx = buttons.length - 1;
    if (nextIdx === null) return;
    event.preventDefault();
    toolbarIndex = nextIdx;
    toolbarFocused = true;
    syncToolbarTabindex();
    buttons[nextIdx]?.focus();
  }

  const placeholderRefreshers: Array<() => void> = [];

  $effect(() => {
    void failedImages?.size;
    for (const refresh of placeholderRefreshers) refresh();
  });

  onMount(() => {
    const resolveSig = (id: string) => resolveSignature?.(id) ?? null;
    // Wrap getHTML so saved raw-signature HTML is injected into the serialized string
    // and never placed in a live-document DOM node during ProseMirror serialization.
    const ed = wrapEditorGetHTML(
      new Editor({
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
          ResizableImage.configure({
            allowBase64: true,
            inline: true,
            resize: { enabled: true, minWidth: 32, minHeight: 32, alwaysPreserveAspectRatio: true },
            blockNonDataImages: remoteImages,
            placeholderForSrc: (src) => {
              if (!remoteImages) return { label: t("editor.signatureImageNotSaved") };
              if (failedImages?.has(src)) return { label: t("editor.signatureImageSaveFailed"), failed: true };
              return { label: t("editor.signatureImageSaving") };
            },
            registerPlaceholder: (refresh) => {
              placeholderRefreshers.push(refresh);
              return () => {
                const idx = placeholderRefreshers.indexOf(refresh);
                if (idx !== -1) placeholderRefreshers.splice(idx, 1);
              };
            },
          }),
          RawSignatureBlock.configure({
            resolve: resolveSig,
          }),
          SignatureBlock,
          QuotedOriginal,
        ],
        editorProps: {
          attributes: { class: "prose", role: "textbox", "aria-multiline": "true", "aria-label": untrack(() => label) },
          transformPastedHTML: (html) => sanitizePastedHtml(html, remoteImages),
          handleClick: (view, _pos, event) => {
            // Only the blank space under the last block: a click on the signature itself still edits it.
            if (event.target !== view.dom || event.button !== 0 || event.shiftKey) return false;
            const last = [...view.dom.children].filter((el) => el.getClientRects().length > 0 && el.textContent?.trim()).at(-1);
            if (!last || event.clientY < last.getBoundingClientRect().bottom) return false;
            const selection = blankClickSelection(view.state.doc, hideQuote);
            if (!selection) return false;
            view.dispatch(view.state.tr.setSelection(selection));
            return true;
          },
          handlePaste: (_view, event) => {
            const cd = event.clipboardData;
            if (!cd || disabled) return false;
            const html = cd.getData?.("text/html") ?? "";
            const plain = cd.getData?.("text/plain") ?? "";
            if (onHtmlTextPaste && looksLikeHtmlMarkup(plain)) {
              // Also catch HTML copied from a code block or IDE, where the clipboard
              // carries syntax-highlighted text/html wrapping the escaped HTML source.
              const isRawHtmlSource =
                !html.trim() ||
                looksLikeHtmlMarkup(
                  new DOMParser().parseFromString(html, "text/html").body.textContent ?? "",
                );
              if (isRawHtmlSource) {
                event.preventDefault();
                onHtmlTextPaste(plain);
                return true;
              }
            }
            let file: File | null = null;
            for (const f of cd.files ?? []) {
              if (f.type.startsWith("image/") || f.type === "") { file = f; break; }
            }
            if (!file && cd.items) {
              for (const item of cd.items) {
                if (item.kind === "file" && (item.type.startsWith("image/") || item.type === "")) {
                  file = item.getAsFile();
                  if (file) break;
                }
              }
            }
            if (!file) return false;
            if (html.trim() && !isSingleUnusableImageHtml(html, remoteImages)) return false;
            event.preventDefault();
            void insertClipboardImage(file);
            return true;
          },
        },
        onUpdate: ({ editor: e }) => onchange?.(e.getHTML()),
        onTransaction: ({ transaction }) => {
          // Losing focus changes no toolbar state, and it also fires while Svelte removes the focused editor,
          // when updating state is forbidden.
          if (!transaction.getMeta("blur")) version++;
        },
      }),
      resolveSig,
    );
    editor = ed;
    onready?.(ed);
    const blockLinkNavigation = (event: MouseEvent) => {
      const target = event.target;
      const el = target instanceof Element ? target : (target as Node | null)?.parentElement ?? null;
      if (el?.closest("a")) {
        event.preventDefault();
      }
    };
    host.addEventListener("click", blockLinkNavigation, true);
    host.addEventListener("auxclick", blockLinkNavigation, true);
    return () => {
      host.removeEventListener("click", blockLinkNavigation, true);
      host.removeEventListener("auxclick", blockLinkNavigation, true);
      ed.destroy();
    };
  });

  $effect(() => {
    editor?.setEditable(!disabled);
    editor?.setOptions({ editorProps: { ...editor.options.editorProps, attributes: { class: "prose", role: "textbox", "aria-multiline": "true", "aria-label": label } } });
  });

  function active(name: string): boolean {
    void version;
    return !!editor?.isActive(name);
  }

  function activeResizableImage(): boolean {
    void version;
    if (!editor?.isActive("image")) return false;
    const { from } = editor.state.selection;
    const src = editor.getAttributes("image").src;
    return !isImageBlockedInDoc(editor.state.doc, from, src, remoteImages);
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
      linkError = t("editor.linkInvalid");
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

  /** The image button: the native picker when provided, else the browser's file input. */
  /** Whether the image fits the remaining size budget; sets the error when it does not. */
  function fitsBudget(src: string): boolean {
    if (maxHtmlBytes === undefined || !editor || imageFitsBudget(editor.getHTML(), src, maxHtmlBytes)) return true;
    imageError = t("editor.imageNoSpace");
    return false;
  }

  async function insertClipboardImage(file: File) {
    imageError = null;
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const prepare = prepareClipboardImage ?? ((b: Uint8Array, name: string) => api.prepareInlineImage(Array.from(b), name, maxImageWidth));
      const image = await prepare(bytes, file.name || "image.png");
      if (image && editor && fitsBudget(image.src)) {
        if (image.width && image.height) originalSizes.set(image.src, { width: image.width, height: image.height });
        run((c) => c.setImage({ src: image.src, alt: image.name ?? "", ...insertSize(image.width, image.height) }));
      }
    } catch (e) {
      imageError = userMessage(e);
    }
  }

  function applyImageScale(fraction: number) {
    if (!editor || disabled) return;
    const attrs = editor.getAttributes("image");
    const src = String(attrs.src ?? "");
    const imgEl = host?.querySelector<HTMLImageElement>(".ProseMirror-selectednode img")
      ?? (src ? host?.querySelector<HTMLImageElement>(`img[src="${CSS.escape(src)}"]`) : null);
    const known = originalSizes.get(src);
    const baseW = imgEl && imgEl.naturalWidth > 0 ? imgEl.naturalWidth : known?.width ?? (Number(attrs.width) || 600);
    const baseH = imgEl && imgEl.naturalHeight > 0 ? imgEl.naturalHeight : known?.height ?? (Number(attrs.height) || 0);
    const width = Math.max(32, Math.round(baseW * fraction));
    // The height follows the width, so the picture is never stretched (a thin banner stays thin).
    const height = baseH > 0 ? Math.max(1, Math.round((width * baseH) / baseW)) : undefined;
    // Keep the image selected and focus on the preset button so keyboard users can pick another size.
    const pos = editor.state.selection.from;
    editor.chain().updateAttributes("image", height ? { width, height } : { width }).setNodeSelection(pos).run();
  }

  async function insertImage() {
    if (!pickLocalImage) {
      imageInput.click();
      return;
    }
    imageError = null;
    try {
      const image = await pickLocalImage();
      if (image && editor && fitsBudget(image.src)) {
        if (image.width && image.height) originalSizes.set(image.src, { width: image.width, height: image.height });
        run((c) => c.setImage({ src: image.src, alt: image.name ?? "", ...insertSize(image.width, image.height) }));
      }
    } catch (e) {
      imageError = userMessage(e);
    }
  }

  function pickImage(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    imageError = null;
    if (!file || !editor) return;
    if (!file.type.startsWith("image/")) {
      imageError = t("editor.imageChooseFile");
      return;
    }
    if (file.size > maxImageBytes) {
      imageError = t("editor.imageTooLarge", { limitKb: Math.round(maxImageBytes / 1000) });
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      const src = reader.result;
      if (typeof src === "string" && fitsBudget(src)) run((c) => c.setImage({ src, alt: file.name }));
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

<!-- svelte-ignore a11y_no_static_element_interactions -- catches Alt+F10 to move focus into the formatting toolbar -->
<div class="editor" class:disabled class:flush class:hideQuote onkeydown={onEditorKeydown}>
  {#if showToolbar}
  <!-- svelte-ignore a11y_interactive_supports_focus, a11y_no_noninteractive_element_interactions -- roving tabindex is managed on the toolbar's real buttons -->
  <div class="toolbar" role="toolbar" aria-label={t("editor.formatting")} bind:this={toolbarEl} onkeydown={onToolbarKeydown} onfocusin={onToolbarFocusIn} onfocusout={onToolbarFocusOut}>
    <button type="button" tabindex={-1} class="icon-btn" class:active={active("bold")} aria-pressed={active("bold")} title={t("editor.boldTitle")} aria-label={t("editor.bold")} {disabled} onclick={() => run((c) => c.toggleBold())}><b>B</b></button>
    <button type="button" tabindex={-1} class="icon-btn" class:active={active("italic")} aria-pressed={active("italic")} title={t("editor.italicTitle")} aria-label={t("editor.italic")} {disabled} onclick={() => run((c) => c.toggleItalic())}><i>I</i></button>
    <button type="button" tabindex={-1} class="icon-btn" class:active={active("underline")} aria-pressed={active("underline")} title={t("editor.underlineTitle")} aria-label={t("editor.underline")} {disabled} onclick={() => run((c) => c.toggleUnderline())}><u>U</u></button>
    <button type="button" tabindex={-1} class="icon-btn" class:active={active("link")} aria-pressed={active("link")} title={t("editor.link")} aria-label={t("editor.link")} {disabled} onclick={openLink}>{@render glyph("link")}</button>
    <span class="sep" aria-hidden="true"></span>
    <button type="button" tabindex={-1} class="icon-btn" class:active={active("bulletList")} aria-pressed={active("bulletList")} title={t("editor.bulletList")} aria-label={t("editor.bulletList")} {disabled} onclick={() => run((c) => c.toggleBulletList())}>{@render glyph("bullets")}</button>
    <button type="button" tabindex={-1} class="icon-btn" class:active={active("orderedList")} aria-pressed={active("orderedList")} title={t("editor.orderedList")} aria-label={t("editor.orderedList")} {disabled} onclick={() => run((c) => c.toggleOrderedList())}>{@render glyph("numbers")}</button>
    <button type="button" tabindex={-1} class="icon-btn" class:active={active("blockquote")} aria-pressed={active("blockquote")} title={t("editor.quote")} aria-label={t("editor.quote")} {disabled} onclick={() => run((c) => c.toggleBlockquote())}>{@render glyph("quote")}</button>
    <span class="sep" aria-hidden="true"></span>
    <button type="button" tabindex={-1} class="icon-btn" title={t("editor.insertImage")} aria-label={t("editor.insertImage")} {disabled} onclick={insertImage}>{@render glyph("image")}</button>
    <button type="button" tabindex={-1} class="icon-btn" title={t("editor.clearFormatting")} aria-label={t("editor.clearFormatting")} {disabled} onclick={() => run((c) => c.clearNodes().unsetAllMarks())}>{@render glyph("clear")}</button>
    {#if extra}<span class="sep" aria-hidden="true"></span>{@render extra()}{/if}
  </div>
  {/if}
  <input bind:this={imageInput} class="sr-only" type="file" accept="image/*" tabindex="-1" aria-hidden="true" onchange={pickImage} />

  {#if linkOpen}
    <!-- A div, not a form: the editor lives inside the composer's form. -->
    <div class="link-bar" role="group" aria-label={t("editor.link")}>
      <input bind:this={linkInput} class="input" bind:value={linkUrl} placeholder="https://example.com" aria-label={t("editor.linkAddress")} spellcheck="false" autocomplete="off" onkeydown={onLinkKeydown} />
      <button class="btn primary" type="button" onclick={applyLink}>{t("editor.apply")}</button>
      <button class="btn quiet" type="button" onclick={removeLink}>{t("editor.removeLink")}</button>
      {#if linkError}<span class="err" role="alert">{linkError}</span>{/if}
    </div>
  {/if}
  {#if activeResizableImage() && !disabled}
    <div class="link-bar image-bar" role="group" aria-label={t("editor.imageSize")}>
      <span class="size-label">{t("editor.imageSize")}</span>
      <button class="btn quiet small" type="button" onclick={() => applyImageScale(0.25)}>{t("editor.imageSmall")}</button>
      <button class="btn quiet small" type="button" onclick={() => applyImageScale(0.5)}>{t("editor.imageMedium")}</button>
      <button class="btn quiet small" type="button" onclick={() => applyImageScale(1)}>{t("editor.imageOriginal")}</button>
    </div>
  {/if}
  {#if imageError}<p class="err pad" role="alert">{imageError}</p>{/if}

  <div class="surface" bind:this={host} use:scrollEdge></div>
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
    color: var(--text-secondary);
  }
  .toolbar .icon-btn :is(b, i, u) {
    color: inherit;
    text-decoration-color: currentColor;
  }
  .toolbar .icon-btn:hover:not(:disabled) {
    color: var(--text-primary);
  }
  /* Pressed formatting reads as selected, not as the flag colour icon buttons use elsewhere. */
  .toolbar .icon-btn.active {
    background: var(--action-quiet-hover);
    color: var(--action-primary);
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
  .size-label {
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .err {
    color: var(--status-danger);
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
    --scroll-fade-bg: var(--surface-base);
  }
  .flush {
    flex: none;
  }
  .flush .surface {
    overflow: visible;
  }
  .flush .surface::after {
    display: none;
  }
  .flush .toolbar {
    padding: 4px 0;
    border-top: 0;
    background: transparent;
  }
  .flush .surface :global(.prose) {
    min-height: 9.5em;
    padding: var(--space-4) 0 var(--space-4);
  }
  .hideQuote .surface :global([data-mindy-quote]) {
    display: none;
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
  .surface :global([data-resize-container]) {
    display: inline-flex;
    max-width: 100%;
    vertical-align: bottom;
  }
  .surface :global([data-resize-wrapper]) {
    position: relative;
    display: inline-flex;
    max-width: 100%;
  }
  .surface :global(.ProseMirror-selectednode [data-resize-wrapper]) {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
  }
  .surface :global([data-resize-handle]) {
    width: 10px;
    height: 10px;
    border-radius: var(--radius-sm);
    background: var(--action-primary);
    border: 1.5px solid var(--surface-base);
    opacity: 0;
    transition: opacity 0.12s;
    z-index: 2;
  }
  .surface :global([data-resize-handle="top"]),
  .surface :global([data-resize-handle="bottom"]),
  .surface :global([data-resize-handle="left"]),
  .surface :global([data-resize-handle="right"]) {
    display: none;
  }
  .surface :global([data-resize-handle="top-left"]) { transform: translate(-50%, -50%); cursor: nwse-resize; }
  .surface :global([data-resize-handle="top-right"]) { transform: translate(50%, -50%); cursor: nesw-resize; }
  .surface :global([data-resize-handle="bottom-left"]) { transform: translate(-50%, 50%); cursor: nesw-resize; }
  .surface :global([data-resize-handle="bottom-right"]) { transform: translate(50%, 50%); cursor: nwse-resize; }
  .surface :global([data-resize-container]:hover [data-resize-handle]),
  .surface :global(.ProseMirror-selectednode [data-resize-handle]) {
    opacity: 1;
  }
  .surface :global(.prose [data-mindy-signature]) {
    margin-top: var(--space-2);
  }
  .surface :global(.prose .ProseMirror-selectednode[data-mindy-signature]) {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
    border-radius: var(--radius-sm);
  }
  .surface :global(.mindy-blocked-image) {
    display: inline-flex;
    align-items: center;
    padding: 2px var(--space-2);
    margin: 0 2px;
    border: 1px dashed var(--border-default);
    border-radius: var(--radius-sm);
    background: var(--surface-subtle);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    line-height: 1.4;
    vertical-align: middle;
    user-select: none;
  }
  .surface :global(.mindy-blocked-image[data-state="failed"]) {
    border-color: var(--status-danger-border);
    background: var(--status-danger-bg);
    color: var(--status-danger);
  }
  .surface :global(.ProseMirror-selectednode.mindy-blocked-image) {
    outline: 2px solid var(--border-focus);
    outline-offset: 1px;
  }
</style>
