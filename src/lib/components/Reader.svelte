<script lang="ts">
  import { addressLabel, folderLabel, formatAddress, formatFullDate, formatSize } from "$lib/format";
  import { mail } from "$lib/store.svelte";
  import { tr } from "$lib/locale.svelte";
  import { api, errorMessage } from "$lib/api";
  import { printDocument, printMessage } from "$lib/message-actions";
  import { toasts } from "$lib/toast.svelte";
  import type { Address } from "$lib/types";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import MessageFrame from "./MessageFrame.svelte";

  const detail = $derived(mail.detail);
  const summary = $derived(mail.find(mail.openUid));
  const imagesBlocked = $derived(detail?.remoteImages === "blocked");
  const senderEmail = $derived(detail?.from[0]?.email ?? "");
  let loadingImages = $state(false);

  async function loadImages(always: boolean) {
    loadingImages = true;
    try {
      if (always && senderEmail) await mail.trustSender(senderEmail);
      else await mail.showRemoteImages();
    } finally {
      loadingImages = false;
    }
  }

  let showAllRecipients = $state(false);
  let moveMenu = $state<{ x: number; y: number } | null>(null);
  let saving = $state<number | null>(null);

  $effect(() => {
    void mail.openUid;
    showAllRecipients = false;
    moveMenu = null;
  });

  const moveTargets = $derived.by((): MenuItem[] => {
    const loc = mail.activeLocation;
    const uid = mail.openUid;
    if (!loc || uid === null) return [];
    return (mail.folders[loc.accountId] ?? [])
      .filter((f) => f.selectable && f.path !== loc.folder)
      .map((f) => ({
        label: f.role ? folderLabel(f) : f.delimiter ? f.path.split(f.delimiter).join(" / ") : folderLabel(f),
        icon: "folder",
        run: () => void mail.moveMessage(uid, f.path),
      }));
  });

  function openMove(event: MouseEvent) {
    const r = (event.currentTarget as HTMLElement).getBoundingClientRect();
    moveMenu = { x: r.left, y: r.bottom + 4 };
  }

  async function save(index: number) {
    if (!detail) return;
    saving = index;
    await mail.saveAttachment(detail.uid, index);
    saving = null;
  }

  let actionBusy = $state(false);

  async function messageAction(action: "print" | "export") {
    const loc = mail.activeLocation;
    const message = detail;
    if (!loc || !message || actionBusy) return;
    const location = { accountId: loc.accountId, folder: loc.folder, uid: message.uid };
    actionBusy = true;
    try {
      if (action === "print") await printMessage(location, api.getPrintMessage, printDocument);
      else {
        const path = await api.exportMessage(location.accountId, location.folder, location.uid);
        if (path) toasts.success(tr(`Saved to ${path}`, `Guardado en ${path}`));
      }
    } catch (e) {
      toasts.error(tr(`Could not ${action === "print" ? "print" : "export"} message: ${errorMessage(e)}`, `No se pudo ${action === "print" ? "imprimir" : "exportar"} el mensaje: ${errorMessage(e)}`));
    } finally { actionBusy = false; }
  }

  function people(list: Address[]) {
    return list.map(formatAddress).join(", ");
  }
</script>

<section class="reader" aria-label={tr("Message", "Mensaje")}>
  {#if mail.openUid === null}
    <div class="empty">
      <Icon name="mail" size={28} />
      <p>{tr("Select a message to read it.", "Selecciona un mensaje para leerlo.")}</p>
      <p class="keys"><kbd>J</kbd> <kbd>K</kbd> {tr("move", "mover") } · <kbd>Enter</kbd> {tr("open", "abrir")} · <kbd>Ctrl</kbd>+<kbd>N</kbd> {tr("compose", "redactar")} · <kbd>Ctrl</kbd>+<kbd>K</kbd> {tr("search", "buscar")} · <kbd>?</kbd> {tr("all shortcuts", "todos los atajos")}</p>
    </div>
  {:else}
    <div class="toolbar" role="toolbar" aria-label={tr("Message actions", "Acciones del mensaje")}>
      <button class="icon-btn" type="button" title={tr("Reply (Ctrl+R)", "Responder (Ctrl+R)")} aria-label={tr("Reply", "Responder")} disabled={!detail} onclick={() => mail.startCompose("reply")}><Icon name="reply" /></button>
      <button class="icon-btn" type="button" title={tr("Reply all (Ctrl+Shift+R)", "Responder a todos (Ctrl+Shift+R)")} aria-label={tr("Reply all", "Responder a todos")} disabled={!detail} onclick={() => mail.startCompose("replyAll")}><Icon name="replyAll" /></button>
      <button class="icon-btn" type="button" title={tr("Forward (Ctrl+L)", "Reenviar (Ctrl+L)")} aria-label={tr("Forward", "Reenviar")} disabled={!detail} onclick={() => mail.startCompose("forward")}><Icon name="forward" /></button>
      <span class="sep" aria-hidden="true"></span>
      <button class="icon-btn" type="button" title={tr("Mark as unread", "Marcar como no leído")} aria-label={tr("Mark as unread", "Marcar como no leído")} disabled={!summary} onclick={() => mail.openUid !== null && mail.setSeen(mail.openUid, false)}><Icon name="mail" /></button>
      <button
        class={["icon-btn", summary?.flagged && "active"]}
        type="button"
        title={summary?.flagged ? tr("Unflag (S)", "Quitar destacado (S)") : tr("Flag (S)", "Destacar (S)")}
        aria-label={summary?.flagged ? tr("Unflag", "Quitar destacado") : tr("Flag", "Destacar")}
        aria-pressed={!!summary?.flagged}
        disabled={!summary}
        onclick={() => mail.openUid !== null && mail.toggleFlag(mail.openUid)}><Icon name="star" filled={!!summary?.flagged} /></button
      >
      <button class="icon-btn" type="button" title={tr("Archive", "Archivar")} aria-label={tr("Archive", "Archivar")} disabled={!summary || mail.batchBusy || mail.specialBusy} onclick={() => mail.openUid !== null && mail.moveToSpecial("archive", [mail.openUid])}><Icon name="archive" /></button>
      <button class="icon-btn" type="button" title={tr("Mark as junk", "Marcar como correo no deseado")} aria-label={tr("Mark as junk", "Marcar como correo no deseado")} disabled={!summary || mail.batchBusy || mail.specialBusy} onclick={() => mail.openUid !== null && mail.moveToSpecial("junk", [mail.openUid])}><Icon name="junk" /></button>
      <button class="icon-btn" type="button" title={tr("Move to folder", "Mover a carpeta")} aria-label={tr("Move to folder", "Mover a carpeta")} aria-haspopup="menu" disabled={!summary || !moveTargets.length} onclick={openMove}><Icon name="move" /></button>
      <button class="icon-btn danger" type="button" title={tr("Delete (Del)", "Eliminar (Del)")} aria-label={tr("Delete", "Eliminar")} disabled={!summary} onclick={() => mail.openUid !== null && mail.deleteMessage(mail.openUid)}><Icon name="trash" /></button>
      <button class="btn small" type="button" disabled={!detail || actionBusy} onclick={() => messageAction("print")}>{tr("Print / Save PDF", "Imprimir / Guardar PDF")}</button>
      <button class="btn small" type="button" disabled={!detail || actionBusy} onclick={() => messageAction("export")}>{tr("Export .eml", "Exportar .eml")}</button>
      <span class="grow"></span>
      <button class="icon-btn" type="button" title={tr("Close (Esc)", "Cerrar (Esc)")} aria-label={tr("Close message", "Cerrar mensaje")} onclick={() => mail.closeReader()}><Icon name="x" /></button>
    </div>

    <div class="scroll">
      {#if mail.detailLoading}
        <div class="loading" aria-busy="true" aria-label={tr("Loading message", "Cargando mensaje")}>
          <span class="skeleton" style:width="60%" style:height="20px"></span>
          <span class="skeleton" style:width="35%"></span>
          <span class="skeleton" style:width="25%"></span>
          <div class="gap"></div>
          {#each [92, 85, 96, 70, 40] as w, i (i)}<span class="skeleton" style:width="{w}%"></span>{/each}
        </div>
      {:else if mail.detailError}
        <div class="error" role="alert">
          <Icon name="alert" size={22} />
          <p class="title">{tr("Couldn’t open this message", "No se pudo abrir este mensaje")}</p>
          <p class="detail">{mail.detailError}</p>
          <button class="btn" type="button" onclick={() => mail.openUid !== null && mail.open(mail.openUid)}>{tr("Try again", "Intentar de nuevo")}</button>
        </div>
      {:else if detail}
        <article>
          <h2 class="subject">{detail.subject || tr("(no subject)", "(sin asunto)")}</h2>
          <div class="meta">
            <div class="from-line">
              <span class="from-name">{addressLabel(detail.from[0]) || tr("(unknown sender)", "(remitente desconocido)")}</span>
              {#if detail.from[0]?.name}<span class="from-email">&lt;{detail.from[0].email}&gt;</span>{/if}
              <time class="date num" datetime={detail.date ?? undefined}>{formatFullDate(detail.date)}</time>
            </div>
            <dl class={["recipients", showAllRecipients && "all"]}>
              {#if detail.to.length}<dt>{tr("To", "Para")}</dt><dd>{people(detail.to)}</dd>{/if}
              {#if detail.cc.length}<dt>Cc</dt><dd>{people(detail.cc)}</dd>{/if}
              {#if detail.replyTo.length}<dt>{tr("Reply-To", "Responder a")}</dt><dd>{people(detail.replyTo)}</dd>{/if}
            </dl>
            {#if detail.to.length + detail.cc.length > 2}
              <button class="toggle" type="button" onclick={() => (showAllRecipients = !showAllRecipients)}>
                {showAllRecipients ? tr("Show less", "Mostrar menos") : tr("Show all recipients", "Mostrar todos los destinatarios")}
              </button>
            {/if}
          </div>

          {#if detail.attachments.length}
            <ul class="attachments" aria-label={tr("Attachments", "Archivos adjuntos")}>
              {#each detail.attachments as a (a.index)}
                <li>
                  <Icon name="paperclip" size={14} />
                  <span class="att-name" title={a.filename}>{a.filename || tr("attachment", "archivo adjunto")}</span>
                  <span class="att-size num">{formatSize(a.size)}</span>
                  <button class="icon-btn small" type="button" aria-label={tr(`Save ${a.filename}`, `Guardar ${a.filename}`)} title={tr("Save…", "Guardar…")} disabled={saving === a.index} onclick={() => save(a.index)}>
                    {#if saving === a.index}<span class="spinner"></span>{:else}<Icon name="download" size={14} />{/if}
                  </button>
                </li>
              {/each}
            </ul>
          {/if}

          {#if imagesBlocked}
            <div class="notice" role="status">
              <Icon name="imageOff" size={14} />
              <span class="notice-text">{tr("Remote images are blocked to protect your privacy.", "Las imágenes remotas están bloqueadas para proteger tu privacidad.")}</span>
              <button class="btn small" type="button" disabled={loadingImages} onclick={() => loadImages(false)}>{tr("Show images", "Mostrar imágenes")}</button>
              {#if senderEmail}
                <button class="btn small" type="button" disabled={loadingImages} onclick={() => loadImages(true)}>{tr(`Always show from ${senderEmail}`, `Mostrar siempre las imágenes de ${senderEmail}`)}</button>
              {/if}
            </div>
          {/if}

          <div class="body">
            {#if detail.html.trim()}
              <MessageFrame html={detail.html} title={tr(`Message body: ${detail.subject}`, `Contenido del mensaje: ${detail.subject}`)} />
            {:else}
              <pre class="plain">{detail.text}</pre>
            {/if}
          </div>
        </article>
      {/if}
    </div>
  {/if}
</section>

{#if moveMenu}
  <Menu x={moveMenu.x} y={moveMenu.y} label={tr("Move to folder", "Mover a carpeta")} items={moveTargets} onclose={() => (moveMenu = null)} />
{/if}

<style>
  .reader {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    background: var(--canvas-content);
  }
  .empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    color: var(--text-secondary);
  }
  .empty p {
    margin: 0;
  }
  .keys {
    font-size: var(--text-sm);
    color: var(--text-disabled);
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: var(--space-3) var(--space-3) var(--space-2) var(--space-4);
    min-height: 52px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .sep {
    width: 1px;
    height: 18px;
    margin: 0 6px;
    background: var(--border-default);
  }
  .grow {
    flex: 1;
  }
  .icon-btn.danger:hover:not(:disabled) {
    color: var(--status-danger);
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
  }
  article {
    max-width: 860px;
    margin: 0 auto;
    padding: var(--space-5) var(--space-8) var(--space-8);
  }
  .subject {
    margin: 0 0 var(--space-3);
    font-family: var(--font-display);
    font-size: var(--text-xl);
    font-weight: 600;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .meta {
    padding-bottom: var(--space-3);
    border-bottom: 1px solid var(--border-subtle);
  }
  .from-line {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 6px;
  }
  .from-name {
    font-weight: 600;
  }
  .from-email {
    color: var(--text-secondary);
    unicode-bidi: isolate;
  }
  .date {
    margin-inline-start: auto;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .recipients {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 2px var(--space-2);
    margin: 6px 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .recipients dt {
    color: var(--text-disabled);
  }
  .recipients dd {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    unicode-bidi: isolate;
  }
  .recipients.all dd {
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .toggle {
    margin-top: 4px;
    padding: 0;
    border: 0;
    background: none;
    font-size: var(--text-sm);
    color: var(--text-link);
  }
  .toggle:hover {
    text-decoration: underline;
  }
  .attachments {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: var(--space-3) 0 0;
    padding: 0;
    list-style: none;
  }
  .attachments li {
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 280px;
    padding: 3px 3px 3px 10px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-subtle);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .att-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-primary);
  }
  .icon-btn.small {
    width: 24px;
    height: 24px;
  }
  .notice {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    margin: var(--space-3) 0 0;
    padding: 6px 10px;
    border-radius: var(--radius-md);
    background: var(--status-warning-bg);
    color: var(--status-warning);
    font-size: var(--text-sm);
  }
  .notice-text {
    flex: 1 1 auto;
  }
  .btn.small {
    min-height: 26px;
    padding: 2px 10px;
    font-size: var(--text-sm);
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .body {
    margin-top: var(--space-4);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  /* Mail HTML is authored for light backgrounds; in the dark theme present it on its own light sheet. */
  :global(:root[data-theme="dark"]) .body {
    background: #ffffff;
    padding: var(--space-3) var(--space-4);
  }
  .plain {
    margin: 0;
    font-family: var(--font-ui);
    font-size: 14px;
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  :global(:root[data-theme="dark"]) .plain {
    color: #172033;
  }
  .loading {
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-width: 860px;
    margin: 0 auto;
    padding: var(--space-6) var(--space-8);
  }
  .loading .skeleton {
    display: block;
    height: 11px;
  }
  .gap {
    height: var(--space-4);
  }
  .error {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-8);
    text-align: center;
    color: var(--text-secondary);
  }
  .error :global(svg) {
    color: var(--status-danger);
  }
  .error p {
    margin: 0;
  }
  .error .title {
    font-weight: 600;
    color: var(--text-primary);
  }
  .error .detail {
    font-size: var(--text-sm);
    overflow-wrap: anywhere;
  }
</style>
