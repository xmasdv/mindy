<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { api } from "#lib/api";
  import { imageFailureMessage, userMessage } from "#lib/errors";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import { adoptCanonical, createAutosave, previewHtml, remoteImageUrls, SIGNATURE_MAX_HTML_BYTES, type AutosaveState } from "#lib/signatures";
  import type { Editor } from "@tiptap/core";
  import type { OptimizeSummary, Signature, SignatureDefaultKind } from "#lib/types";
  import { onDestroy, onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import Icon from "./Icon.svelte";
  import SectionHeader from "./settings/SectionHeader.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Modal from "./Modal.svelte";
  import RichTextEditor from "./RichTextEditor.svelte";
  import Card from "./settings/Card.svelte";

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
  let saveState = $state<AutosaveState>("idle");
  let error = $state<string | null>(null);
  let editorRef: Editor | null = null;
  /** Remote images that failed to embed while this sheet is open: not fetched again. */
  let failedImages = new SvelteSet<string>();
  let imageProblems = $state<string[]>([]);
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
    for (const url of remoteImageUrls(saved.html)) failedImages.add(url);
    imageProblems = (saved.imageFailures ?? []).map((f) => `${f.url ? `${f.url}: ` : ""}${imageFailureMessage(f)}`);
    // Continue from the canonical HTML (images embedded), so the next save never
    // downloads an image again or turns it back into its link. If the user typed
    // meanwhile, only the embedded images are merged into the current document.
    const adopted = adoptCanonical(html, saved.replacements ?? []);
    if (adopted !== null && editorRef) {
      const { from, to } = editorRef.state.selection;
      editorRef.commands.setContent(adopted, { emitUpdate: false });
      const end = editorRef.state.doc.content.size;
      editorRef.commands.setTextSelection({ from: Math.min(from, end), to: Math.min(to, end) });
      html = editorRef.getHTML();
    }
    return true;
  }

  function openSheet(signature: Signature | null) {
    autosave.cancel();
    selectedId = signature ? signature.id : "";
    name = signature?.name ?? "";
    html = signature?.html ?? "";
    initialHtml = signature?.html ?? "<p></p>";
    saveState = "idle";
    error = null;
    failedImages = new SvelteSet();
    imageProblems = [];
  }

  async function done() {
    try {
      await autosave.flush();
    } catch {
      return; // the error stays visible in the sheet
    }
    selectedId = null;
    editorRef = null;
  }

  function edited() {
    autosave.schedule();
  }

  async function duplicate(signature: Signature) {
    try {
      await mail.saveSignature({ id: "", name: tr(`${signature.name} (copy)`, `${signature.name} (copia)`).slice(0, 80), html: signature.html });
    } catch (e) {
      toasts.error(tr(`Could not duplicate signature: ${userMessage(e)}`, `No se pudo duplicar la firma: ${userMessage(e)}`));
    }
  }

  function openMenu(event: MouseEvent, signature: Signature) {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: rect.right - 180,
      y: rect.bottom + 4,
      label: tr(`Actions for ${signature.name}`, `Acciones para ${signature.name}`),
      items: [
        { label: tr("Edit", "Editar"), icon: "compose", run: () => openSheet(signature) },
        { label: tr("Duplicate", "Duplicar"), icon: "all", run: () => void duplicate(signature) },
        { label: tr("Delete", "Eliminar"), icon: "trash", danger: true, run: () => mail.softDeleteSignature(signature) },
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
      ? tr("Add a name to save", "Escribe un nombre para guardar")
      : saveState === "saving"
        ? tr("Saving…", "Guardando…")
        : saveState === "pending"
          ? tr("Unsaved changes…", "Cambios sin guardar…")
          : saveState === "saved"
            ? tr("Saved", "Guardado")
            : "",
  );
</script>

<section class="signatures" aria-label={tr("Signatures", "Firmas")}>
  <SectionHeader title={tr("Signatures", "Firmas")}>
    {#snippet actions()}
      <button type="button" class="btn quiet" disabled={optimizing || !mail.prefs.visibleSignatures.length} aria-describedby="optimize-hint" onclick={optimize}>{optimizing ? tr("Optimizing…", "Optimizando…") : tr("Optimize signatures", "Optimizar firmas")}</button>
      <button type="button" class="btn quiet" onclick={() => openSheet(null)}><Icon name="plus" size={14} /> {tr("New signature", "Nueva firma")}</button>
    {/snippet}
  </SectionHeader>
  <p id="optimize-hint" class="hint">{tr("Optimize signatures embeds the images signatures load from the internet and shrinks large ones, so every recipient sees them without downloading anything.", "Optimizar firmas incrusta las imágenes que las firmas cargan desde internet y reduce las grandes, para que todos los destinatarios las vean sin descargar nada.")}</p>
  {#if optimizeSummary}
    <div class="summary" role="status">
      <span>{tr(`${optimizeSummary.embedded} images embedded, ${optimizeSummary.optimized} optimized, ${optimizeSummary.failed.length} failed.`, `${optimizeSummary.embedded} imágenes incrustadas, ${optimizeSummary.optimized} optimizadas, ${optimizeSummary.failed.length} con error.`)}</span>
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

  {#if mail.prefs.visibleSignatures.length}
    <ul class="cards" aria-label={tr("Saved signatures", "Firmas guardadas")}>
      {#each mail.prefs.visibleSignatures as s (s.id)}
        <li class="sig">
          <div class="sig-head">
            <button type="button" class="sig-name" onclick={() => openSheet(s)} title={tr("Edit", "Editar")}>{s.name}</button>
            <button type="button" class="icon-btn" aria-haspopup="menu" aria-label={tr(`Actions for ${s.name}`, `Acciones para ${s.name}`)} onclick={(e) => openMenu(e, s)}><Icon name="more" size={16} /></button>
          </div>
          <button type="button" class="preview" tabindex="-1" aria-hidden="true" onclick={() => openSheet(s)}>
            <!-- eslint-disable-next-line svelte/no-at-html-tags -- signatures are sanitized by the backend when saved, and previewHtml drops every remote image -->
            {@html previewHtml(s.html)}
          </button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="empty">{tr("No signatures yet. Create one to add it to your messages.", "Aún no hay firmas. Crea una para agregarla a tus mensajes.")}</p>
  {/if}

  <SectionHeader title={tr("Default signature", "Firma predeterminada")} />
  <Card>
    <div class="table" role="table" aria-label={tr("Default signature per account", "Firma predeterminada por cuenta")}>
      <div class="tr th" role="row">
        <span role="columnheader">{tr("Account", "Cuenta")}</span>
        <span role="columnheader">{tr("New messages", "Mensajes nuevos")}</span>
        <span role="columnheader">{tr("Replies and forwards", "Respuestas y reenvíos")}</span>
      </div>
      {#each mail.accounts.items as account (account.id)}
        <div class="tr" role="row">
          <span class="who" role="cell" title={account.email}>{account.email}</span>
          {#each [["new", mail.prefs.signatureDefaults, tr("New messages", "Mensajes nuevos")], ["reply", mail.prefs.signatureReplyDefaults, tr("Replies and forwards", "Respuestas y reenvíos")]] as const as [kind, map, label] (kind)}
            <span role="cell">
              <ThemedSelect
                variant="field"
                label={`${label}: ${account.email}`}
                value={map[account.id] ?? ""}
                options={[{ value: "", label: tr("None", "Ninguna") }, ...mail.prefs.visibleSignatures.map((s) => ({ value: s.id, label: s.name }))]}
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
</section>

{#if menu}
  <Menu x={menu.x} y={menu.y} items={menu.items} label={menu.label} onclose={() => (menu = null)} />
{/if}

{#if selectedId !== null}
  <Modal labelledby="{uid}-title" width="620px" onrequestclose={done}>
    <div class="sheet">
      <header class="sheet-head">
        <h3 id="{uid}-title">{selectedId ? tr("Edit signature", "Editar firma") : tr("New signature", "Nueva firma")}</h3>
        <span class="status" role="status" aria-live="polite">{statusText}</span>
      </header>
      <label class="field">
        <span class="field-label">{tr("Name", "Nombre")}</span>
        <input class="input" bind:value={name} oninput={edited} placeholder={tr("Work, Personal…", "Trabajo, personal…")} maxlength="80" />
      </label>
      <div class="editor-box">
        <RichTextEditor content={initialHtml} label={tr("Signature", "Firma")} remoteImages maxImageBytes={MAX_IMAGE_BYTES} maxHtmlBytes={SIGNATURE_MAX_HTML_BYTES} pickImage={api.pickSignatureImage} onready={(e) => (editorRef = e)} onchange={(value) => { if (value !== html) { html = value; edited(); } }} />
      </div>
      {#if error}
        <div class="alert" role="alert"><Icon name="alert" /> <span>{error}</span></div>
      {/if}
      {#if imageProblems.length}
        <div class="summary" role="status">
          <span>{tr("Some images could not be embedded; your text was saved.", "No se pudieron incrustar algunas imágenes; tu texto se guardó.")}</span>
          <ul>
            {#each imageProblems as problem, i (i)}
              <li>{problem}</li>
            {/each}
          </ul>
        </div>
      {/if}
      <footer class="sheet-foot">
        <button type="button" class="btn primary" onclick={done}>{tr("Done", "Listo")}</button>
      </footer>
    </div>
  </Modal>
{/if}

<style>
  .signatures {
    display: flex;
    flex-direction: column;
  }
  .hint {
    margin: 0 0 var(--space-3);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .summary {
    margin: 0 0 var(--space-3);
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
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--surface-base);
    transition: border-color var(--dur-fast) var(--ease);
  }
  .sig:hover,
  .sig:focus-within {
    border-color: var(--border-strong);
  }
  .sig-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-2) 0 var(--space-3);
  }
  .sig-name {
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
    pointer-events: none;
    -webkit-mask-image: linear-gradient(#000 70%, transparent);
    mask-image: linear-gradient(#000 70%, transparent);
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
    padding: var(--space-2) var(--space-4);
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
    gap: var(--space-3);
    padding: var(--space-4);
  }
  .sheet-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-3);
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
  .sheet-foot {
    display: flex;
    justify-content: flex-end;
  }
</style>
