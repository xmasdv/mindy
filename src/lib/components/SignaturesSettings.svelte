<script lang="ts">
  import { t } from "#lib/i18n";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { api } from "#lib/api";
  import { imageFailureMessage, userMessage } from "#lib/errors";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import { undoSignatureDelete } from "#lib/mail/signatures";
  import { insertSize } from "#lib/editor/extensions";
  import { escapeHtml } from "#lib/format";
  import { adoptCanonical, createAutosave, hasNonDataImage, imageFitsBudget, needsHtmlMode, previewHtml, redactImageUrl, remoteImageUrls, replaceImageSrc, SIGNATURE_MAX_HTML_BYTES, type AutosaveState } from "#lib/signatures";
  import type { Editor } from "@tiptap/core";
  import type { OptimizeSummary, Signature, SignatureDefaultKind } from "#lib/types";
  import { onDestroy, onMount, tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import Icon from "./Icon.svelte";
  import SectionHeader from "./settings/SectionHeader.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Modal from "./Modal.svelte";
  import RichTextEditor from "./RichTextEditor.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";

  const uid = $props.id();
  // Images picked from disk are optimized by the backend; this only limits the browser fallback.
  const MAX_IMAGE_BYTES = 300_000;

  let optimizing = $state(false);
  let optimizeSummary = $state<OptimizeSummary | null>(null);
  let optimizeError = $state<string | null>(null);

  async function optimize() {
    optimizing = true;
    optimizeSummary = null;
    optimizeError = null;
    try {
      optimizeSummary = await mail.optimizeSignatures();
    } catch (e) {
      optimizeError = userMessage(e);
    } finally {
      optimizing = false;
    }
  }

  /** Id of the signature in the sheet; "" while it is new and not saved yet; null when closed. */
  let selectedId = $state<string | null>(null);
  let name = $state("");
  let html = $state("");
  let initialHtml = $state("");
  let editorMode = $state<"visual" | "html">("visual");
  let saveState = $state<AutosaveState>("idle");
  let error = $state<string | null>(null);
  let nameInput = $state<HTMLInputElement>();
  let htmlTextarea = $state<HTMLTextAreaElement>();
  let editorRef: Editor | null = null;
  /** Remote images that failed to embed while this sheet is open: not fetched again. */
  const failedImages = new SvelteSet<string>();
  let imageProblems = $state<{ url?: string; message: string }[]>([]);
  let defaultError = $state<string | null>(null);
  let menu = $state<{ x: number; y: number; items: MenuItem[]; label: string } | null>(null);

  const autosave = createAutosave({
    save: persist,
    onState: (state, e) => {
      saveState = state;
      error = state === "error" ? userMessage(e) : null;
    },
  });

  onMount(() => {
    void mail.ensureSignatures();
  });
  // Closing Settings with the sheet open still keeps the last edit.
  onDestroy(() => {
    if (selectedId !== null) void autosave.flush().catch(() => {});
  });

  /** Saves the sheet. Nothing to save yet without a name, or when nothing changed. */
  async function persist(): Promise<boolean> {
    const trimmed = name.trim();
    if (selectedId === null || !trimmed) return false;
    const current = selectedId ? mail.prefs.signatures.find((s) => s.id === selectedId) : undefined;
    if (current && current.name === trimmed && current.html === html) return false;
    const sent = html;
    const saved = await mail.saveSignature({ id: selectedId, name: trimmed, html: sent }, [...failedImages]);
    selectedId = saved.id;
    // What is still a link was not embedded: do not try it again in this session.
    const remainingUrls = new Set(remoteImageUrls(saved.html));
    for (const url of remainingUrls) failedImages.add(url);
    const newProblems = (saved.imageFailures ?? []).map((f) => ({
      url: f.url || undefined,
      message: `${f.url ? `${f.url}: ` : ""}${imageFailureMessage(f)}`,
    }));
    const seenUrls = new Set(newProblems.map((p) => p.url).filter(Boolean));
    const stillPresent = imageProblems.filter((p) => p.url && !seenUrls.has(p.url) && failedImages.has(p.url) && remainingUrls.has(p.url));
    imageProblems = [...stillPresent, ...newProblems];
    // Continue from the canonical HTML (images embedded), so the next save never
    // downloads an image again or turns it back into its link. If the user typed
    // meanwhile, only the embedded images are merged into the current document.
    const adopted = adoptCanonical(html, saved.replacements ?? []);
    if (adopted !== null) {
      if (editorMode === "visual" && editorRef) {
        const { from, to } = editorRef.state.selection;
        editorRef.commands.setContent(adopted, { emitUpdate: false });
        const end = editorRef.state.doc.content.size;
        editorRef.commands.setTextSelection({ from: Math.min(from, end), to: Math.min(to, end) });
        html = editorRef.getHTML();
      } else {
        html = adopted;
      }
    }
    return true;
  }

  const visualDisabled = $derived(needsHtmlMode(html) || hasNonDataImage(html));

  function openSheet(signature: Signature | null) {
    autosave.cancel();
    selectedId = signature ? signature.id : "";
    name = signature?.name ?? "";
    html = signature?.html ?? "";
    initialHtml = signature?.html ?? "<p></p>";
    editorMode = signature && (needsHtmlMode(signature.html) || hasNonDataImage(signature.html)) ? "html" : "visual";
    editorRef = null;
    saveState = "idle";
    error = null;
    failedImages.clear();
    imageProblems = [];
  }

  function setEditorMode(mode: "visual" | "html") {
    if (mode === editorMode) return;
    if (mode === "visual" && visualDisabled) return;
    if (mode === "visual") {
      initialHtml = html || "<p></p>";
    } else {
      editorRef = null;
    }
    editorMode = mode;
  }

  function handleHtmlTextPaste(pasted: string) {
    html = pasted;
    editorRef = null;
    editorMode = "html";
    edited();
  }

  async function done() {
    if (!name.trim()) {
      error = t("signatures.status.needName");
      nameInput?.focus();
      return;
    }
    try {
      await autosave.flush();
    } catch {
      return; // the error stays visible in the sheet
    }
    selectedId = null;
    editorRef = null;
  }

  function edited() {
    if (error && name.trim()) error = null;
    autosave.schedule();
  }

  async function insertHtmlImage() {
    try {
      const picked = await api.pickSignatureImage();
      if (!picked) return;
      if (!imageFitsBudget(html, picked.src, SIGNATURE_MAX_HTML_BYTES)) {
        error = t("editor.imageNoSpace");
        return;
      }
      const sized = insertSize(picked.width, picked.height);
      const attrs = [
        `src="${escapeHtml(picked.src)}"`,
        `alt="${escapeHtml(picked.name ?? "")}"`,
        ...(sized.width ? [`width="${sized.width}"`] : []),
        ...(sized.height ? [`height="${sized.height}"`] : []),
      ];
      const tag = `<img ${attrs.join(" ")}>`;
      if (htmlTextarea) {
        const start = htmlTextarea.selectionStart ?? html.length;
        const end = htmlTextarea.selectionEnd ?? html.length;
        html = html.slice(0, start) + tag + html.slice(end);
        const cursor = start + tag.length;
        await tick();
        htmlTextarea.setSelectionRange(cursor, cursor);
        htmlTextarea.focus();
      } else {
        html += tag;
      }
      error = null;
      edited();
    } catch (e) {
      error = userMessage(e);
    }
  }

  async function replaceFailedImage(url: string) {
    try {
      const picked = await api.pickSignatureImage();
      if (!picked) return;
      if (!imageFitsBudget(replaceImageSrc(html, url, "") ?? html, picked.src, SIGNATURE_MAX_HTML_BYTES)) {
        error = t("editor.imageNoSpace");
        return;
      }
      const replaced = replaceImageSrc(html, url, picked.src);
      if (replaced === null) return;
      if (editorMode === "visual" && editorRef) {
        const { from, to } = editorRef.state.selection;
        editorRef.commands.setContent(replaced, { emitUpdate: false });
        const end = editorRef.state.doc.content.size;
        editorRef.commands.setTextSelection({ from: Math.min(from, end), to: Math.min(to, end) });
        html = editorRef.getHTML();
      } else {
        html = replaced;
      }
      failedImages.delete(url);
      for (const existing of [...failedImages]) {
        if (redactImageUrl(existing) === url) failedImages.delete(existing);
      }
      imageProblems = imageProblems.filter((p) => p.url !== url);
      error = null;
      edited();
    } catch (e) {
      error = userMessage(e);
    }
  }

  async function duplicate(signature: Signature) {
    try {
      await mail.saveSignature({ id: "", name: t("signatures.copyName", { name: signature.name }).slice(0, 80), html: signature.html });
    } catch (e) {
      toasts.error(t("signatures.duplicateFailed", { reason: userMessage(e) }));
    }
  }

  function openMenu(event: MouseEvent, signature: Signature) {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: rect.right - 180,
      y: rect.bottom + 4,
      label: t("common.actionsFor", { name: signature.name }),
      items: [
        { label: t("common.edit"), icon: "compose", run: () => openSheet(signature) },
        { label: t("signatures.duplicate"), icon: "all", run: () => void duplicate(signature) },
        { label: t("common.delete"), icon: "trash", danger: true, run: () => mail.softDeleteSignature(signature) },
      ],
    };
  }

  async function setDefault(accountId: string, signatureId: string, kind: SignatureDefaultKind) {
    defaultError = null;
    try {
      await mail.setDefaultSignature(accountId, signatureId || null, kind);
    } catch (e) {
      defaultError = userMessage(e);
    }
  }

  const statusText = $derived(
    !name.trim()
      ? t("signatures.status.needName")
      : saveState === "saving"
        ? t("signatures.status.saving")
        : saveState === "pending"
          ? t("signatures.status.pending")
          : saveState === "saved"
            ? t("signatures.status.saved")
            : "",
  );
</script>

<section class="signatures" aria-label={t("signatures.title")}>
  <SectionHeader title={t("signatures.title")}>
    {#snippet actions()}
      <button type="button" class="btn" onclick={() => openSheet(null)}><Icon name="plus" size={14} /> {t("signatures.new")}</button>
    {/snippet}
  </SectionHeader>
  {#each mail.prefs.pendingSignatureDeletes as deletedId (deletedId)}
    {@const deletedSig = mail.prefs.signatures.find((x) => x.id === deletedId)}
    {#if deletedSig}
      <div class="undo-row" role="status">
        <span>{t("mail.signatures.deleted", { name: deletedSig.name })}</span>
        <button type="button" class="btn quiet" onclick={() => undoSignatureDelete(deletedId)}>{t("common.undo")}</button>
      </div>
    {/if}
  {/each}

  {#if mail.prefs.visibleSignatures.length}
    <ul class="cards" aria-label={t("signatures.savedList")}>
      {#each mail.prefs.visibleSignatures as s (s.id)}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_click_events_have_key_events -- the keyboard-accessible .sig-name button inside opens the same editor -->
        <li class="sig" onclick={(e) => { if (!(e.target as HTMLElement).closest("button")) openSheet(s); }}>
          <div class="sig-head">
            <button type="button" class="sig-name" onclick={() => openSheet(s)} title={t("common.edit")}>{s.name}</button>
            <button type="button" class="icon-btn" aria-haspopup="menu" aria-label={t("common.actionsFor", { name: s.name })} onclick={(e) => openMenu(e, s)}><Icon name="more" size={16} /></button>
          </div>
          <div class="preview" inert>
            <!-- eslint-disable-next-line svelte/no-at-html-tags -- signatures are sanitized by the backend when saved, and previewHtml drops every remote image -->
            {@html previewHtml(s.html)}
          </div>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="empty">{t("signatures.empty")}</p>
  {/if}

  <SectionHeader title={t("signatures.defaultTitle")} />
  <Card>
    <div class="table" role="table" aria-label={t("signatures.defaultTable")}>
      <div class="tr th" role="row">
        <span role="columnheader">{t("folder.form.account")}</span>
        <span role="columnheader">{t("signatures.newMessages")}</span>
        <span role="columnheader">{t("signatures.repliesAndForwards")}</span>
      </div>
      {#each mail.accounts.items as account (account.id)}
        <div class="tr" role="row">
          <span class="who" role="cell" title={account.email}>{account.email}</span>
          {#each [["new", mail.prefs.signatureDefaults, t("signatures.newMessages")], ["reply", mail.prefs.signatureReplyDefaults, t("signatures.repliesAndForwards")]] as const as [kind, map, label] (kind)}
            <span role="cell">
              <ThemedSelect
                variant="field"
                label={`${label}: ${account.email}`}
                value={map[account.id] ?? ""}
                options={[{ value: "", label: t("signatures.none") }, ...mail.prefs.visibleSignatures.map((s) => ({ value: s.id, label: s.name }))]}
                onchange={(v) => setDefault(account.id, v, kind)}
              />
            </span>
          {/each}
        </div>
      {/each}
    </div>
  </Card>
  {#if defaultError}
    <div class="alert" role="alert"><Icon name="alert" /> <span>{defaultError}</span></div>
  {/if}

  <div class="optimize">
    <Card>
      <Row label={t("signatures.optimize")} hint={t("signatures.optimizeHint")}>
        <button type="button" class="btn" aria-label={optimizing ? undefined : t("signatures.optimize")} disabled={optimizing || !mail.prefs.visibleSignatures.length} onclick={optimize}>{optimizing ? t("signatures.optimizing") : t("signatures.optimizeAction")}</button>
      </Row>
    </Card>
  </div>
  {#if optimizeSummary}
    <div class="summary" role="status">
      <span>{t("signatures.optimizeSummary", { embedded: optimizeSummary.embedded, optimized: optimizeSummary.optimized, failed: optimizeSummary.failed.length })}</span>
      {#if optimizeSummary.failed.length}
        <ul>
          {#each optimizeSummary.failed as f (`${f.signature}\u0000${f.url}`)}
            <li>{f.signature}{f.url ? ` — ${f.url}` : ""}: {imageFailureMessage(f)}</li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
  {#if optimizeError}
    <div class="alert" role="alert"><Icon name="alert" /> <span>{optimizeError}</span></div>
  {/if}
</section>

{#if menu}
  <Menu x={menu.x} y={menu.y} items={menu.items} label={menu.label} onclose={() => (menu = null)} />
{/if}

{#if selectedId !== null}
  <Modal labelledby="{uid}-title" width="620px" onrequestclose={done}>
    <div class="sheet">
      <header class="sheet-head">
        <h3 id="{uid}-title">{selectedId ? t("signatures.editTitle") : t("signatures.new")}</h3>
        <span class="status" role="status" aria-live="polite">{statusText}</span>
      </header>
      <div class="sheet-body" use:scrollEdge>
        <label class="field">
          <span class="field-label">{t("common.name")}</span>
          <input class="input" bind:this={nameInput} bind:value={name} oninput={edited} placeholder={t("signatures.namePlaceholder")} maxlength="80" />
        </label>
        <div class="mode-switch" role="group" aria-label={t("signatures.mode.label")} aria-describedby={visualDisabled ? `${uid}-mode-hint` : undefined}>
          <button type="button" class={["mode-btn", editorMode === "visual" && "active"]} aria-pressed={editorMode === "visual"} disabled={visualDisabled} onclick={() => setEditorMode("visual")}>{t("signatures.mode.visual")}</button>
          <button type="button" class={["mode-btn", editorMode === "html" && "active"]} aria-pressed={editorMode === "html"} onclick={() => setEditorMode("html")}>{t("signatures.mode.html")}</button>
        </div>
        {#if visualDisabled}
          <p id="{uid}-mode-hint" class="mode-hint">{t("signatures.mode.htmlOnlyHint")}</p>
        {/if}
        <div class="editor-box">
          {#if editorMode === "visual"}
            <RichTextEditor content={initialHtml} label={t("compose.signature")} remoteImages {failedImages} maxImageBytes={MAX_IMAGE_BYTES} maxHtmlBytes={SIGNATURE_MAX_HTML_BYTES} pickImage={api.pickSignatureImage} onHtmlTextPaste={handleHtmlTextPaste} onready={(e) => (editorRef = e)} onchange={(value) => { if (value !== html) { html = value; edited(); } }} />
          {:else}
            <div class="html-toolbar" role="toolbar" aria-label={t("signatures.htmlTools")}>
              <button type="button" class="btn quiet small" onclick={insertHtmlImage}>
                <Icon name="plus" size={14} /> {t("signatures.insertImage")}
              </button>
            </div>
            <textarea
              bind:this={htmlTextarea}
              class="html-editor"
              aria-label={t("signatures.mode.html")}
              bind:value={html}
              oninput={edited}
              placeholder={t("signatures.htmlPlaceholder")}
              spellcheck="false"
            ></textarea>
          {/if}
        </div>
        {#if error}
          <div class="alert" role="alert"><Icon name="alert" /> <span>{error}</span></div>
        {/if}
        {#if imageProblems.length}
          <div class="summary" role="status">
            <span>{t("signatures.imageProblemsNote")}</span>
            <ul>
              {#each imageProblems as problem, i (i)}
                <li class="problem-item">
                  <span>{problem.message}</span>
                  {#if problem.url}
                    <button type="button" class="btn quiet small" onclick={() => replaceFailedImage(problem.url!)}>
                      {t("signatures.replaceImage")}
                    </button>
                  {/if}
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      </div>
      <footer class="sheet-foot">
        <button type="button" class="btn primary" onclick={done}>{t("common.done")}</button>
      </footer>
    </div>
  </Modal>
{/if}

<style>
  .signatures {
    display: flex;
    flex-direction: column;
  }
  .optimize {
    margin-top: var(--space-4);
  }
  .summary {
    margin: var(--space-3) 0;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .summary ul {
    margin: var(--space-1) 0 0;
    padding-inline-start: var(--space-4);
  }
  .empty {
    margin: 0;
    padding: var(--space-4);
    border: 1px dashed var(--border-default);
    border-radius: var(--radius-md);
    color: var(--text-secondary);
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .sig {
    display: flex;
    flex-direction: column;
    min-width: 0;
    cursor: pointer;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-card);
    background: var(--surface-raised);
    box-shadow: var(--card-shadow);
    transition:
      border-color var(--dur-fast) var(--ease),
      box-shadow var(--dur-fast) var(--ease);
  }
  .sig:hover,
  .sig:focus-within {
    border-color: var(--border-strong);
    box-shadow: var(--btn-shadow-hover);
  }
  .sig-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-2) 0 var(--space-3);
  }
  .sig-name {
    flex: 1;
    min-width: 0;
    padding: 4px 0;
    border: 0;
    background: transparent;
    color: var(--text-primary);
    font-weight: 600;
    text-align: start;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .preview {
    display: block;
    width: 100%;
    max-height: 96px;
    margin: 0;
    padding: var(--space-2) var(--space-3) var(--space-3);
    border: 0;
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    text-align: start;
    overflow: hidden;
    cursor: pointer;
    -webkit-mask-image: linear-gradient(#000 70%, transparent);
    mask-image: linear-gradient(#000 70%, transparent);
  }
  .preview :global(table) {
    max-width: 100%;
    border-collapse: collapse;
  }
  .undo-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin: 0 0 var(--space-3);
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--status-info-border);
    border-radius: var(--radius-md);
    background: var(--status-info-bg);
    font-size: var(--text-sm);
    color: var(--text-primary);
  }
  .preview :global(p) {
    margin: 0 0 4px;
  }
  .preview :global(img) {
    max-width: 100%;
    height: auto;
  }
  .table {
    display: flex;
    flex-direction: column;
  }
  .tr {
    display: grid;
    grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr) minmax(0, 1fr);
    align-items: center;
    gap: var(--space-3);
    padding: 10px 16px;
  }
  .tr + .tr {
    border-top: 1px solid var(--border-subtle);
  }
  .th {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .who {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tr :global(.themed-select) {
    width: 100%;
  }
  @media (max-width: 640px) {
    .tr {
      grid-template-columns: 1fr 1fr;
    }
    .who {
      grid-column: 1 / -1;
    }
    .th span:first-child {
      display: none;
    }
  }
  .sheet {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    gap: var(--space-3);
    padding: var(--space-4);
  }
  .sheet-head {
    flex: none;
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-3);
  }
  .sheet-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    --scroll-fade-bg: var(--surface-overlay);
  }
  .sheet-head h3 {
    margin: 0;
    font-size: var(--text-lg);
  }
  .status {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .editor-box {
    display: flex;
    flex-direction: column;
    height: 280px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .mode-switch {
    display: inline-flex;
    align-self: flex-start;
    padding: 3px;
    border: 1px solid var(--border-subtle);
    border-radius: calc(var(--radius-md) + 2px);
    background: var(--surface-sunken);
    gap: 2px;
  }
  .mode-btn {
    padding: 5px 12px;
    border: 0;
    border-radius: calc(var(--radius-md) - 1px);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    font-weight: 500;
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease),
      box-shadow var(--dur-fast) var(--ease);
  }
  .mode-btn:hover:not(:disabled):not(.active) {
    color: var(--text-primary);
    background: var(--action-quiet-hover);
  }
  .mode-btn.active {
    background: var(--surface-raised);
    color: var(--text-primary);
    font-weight: 600;
    box-shadow: var(--btn-shadow);
  }
  .mode-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .mode-hint {
    margin: calc(var(--space-2) * -1) 0 0;
    font-size: var(--text-xs, var(--text-sm));
    color: var(--text-secondary);
  }
  .html-toolbar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 4px var(--space-2);
    border-bottom: 1px solid var(--border-subtle);
    background: var(--surface-subtle);
  }
  .html-editor {
    flex: 1;
    min-height: 0;
    width: 100%;
    padding: var(--space-3);
    border: 0;
    outline: none;
    resize: none;
    background: var(--surface-base);
    color: var(--text-primary);
    font-family: var(--font-mono, monospace);
    font-size: var(--text-sm);
    line-height: 1.5;
  }
  .problem-item {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .problem-item + .problem-item {
    margin-top: 4px;
  }
  .sheet-foot {
    flex: none;
    display: flex;
    justify-content: flex-end;
  }
</style>
