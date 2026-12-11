<script lang="ts">
  import { addressLabel, folderLabel, formatAddress, formatFullDate, formatSize } from "#lib/format";
  import { mail } from "#lib/store.svelte";
  import { tr } from "#lib/locale.svelte";
  import { api, errorMessage } from "#lib/api";
  import { printDocument, printMessage } from "#lib/message-actions";
  import { toasts } from "#lib/toast.svelte";
  import type { Address } from "#lib/types";
  import { view } from "#lib/view.svelte";
  import { showBackToList } from "#lib/list-actions";
  import { permanentDeleteText } from "#lib/delete-confirm";
  import { canOfferImages, spamActions } from "#lib/spam";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { moveGroups } from "#lib/move-targets";
  import Icon from "./Icon.svelte";
  import ContextMenu, { type ContextItem } from "./ContextMenu.svelte";
  import { chipKeyOpens } from "#lib/attachment-open";
  import { displayAttachmentName, riskWarning, type RiskWarning } from "#lib/attachment-risk";
  import type { AttachmentInfo } from "#lib/types";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import MessageFrame from "./MessageFrame.svelte";
  import InlineComposer from "./InlineComposer.svelte";
  import { avatarHue, initials } from "#lib/reader-avatar";
  import SenderAvatar from "./SenderAvatar.svelte";

  const detail = $derived(mail.detail);
  const summary = $derived(mail.find(mail.openUid));
  const imagesBlocked = $derived(detail?.remoteImages === "blocked");
  const openRole = $derived.by(() => {
    const loc = mail.activeLocation;
    return loc ? mail.folderRole(loc.accountId, loc.folder) : null;
  });
  const imagesOffered = $derived(canOfferImages(openRole));
  const spam = $derived(spamActions([openRole]));
  // Defensive: a body fetched with images allowed is never drawn for a Junk folder.
  const junkImages = $derived(openRole === "junk" && detail?.remoteImages === "shown");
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

  let cmdSlot = $state<HTMLElement | null>(null);
  /** While replying or forwarding inline, the reply's command bar replaces the message toolbar. */
  const composing = $derived(!!detail && !!mail.compose && mail.composeInline);
  let showAllRecipients = $state(false);
  let menu = $state<{ x: number; y: number; label: string; items: MenuItem[]; live?: boolean } | null>(null);
  let showOriginal = $state(false);
  let saving = $state<number | null>(null);

  $effect(() => {
    void mail.openUid;
    showAllRecipients = false;
    menu = null;
    showOriginal = false;
  });

  const moveTargets = $derived.by((): MenuItem[] => {
    const loc = mail.activeLocation;
    const uid = mail.openUid;
    if (!loc || uid === null) return [];
    // Folders of every account, grouped by account (a heading only when there are several).
    const groups = moveGroups(mail.accounts, mail.folders, { accountId: loc.accountId, folder: loc.folder });
    if (!groups.length) return [{ label: tr("Loading folders…", "Cargando carpetas…"), disabled: true, run: () => {} }];
    return groups.flatMap((g): MenuItem[] => [
      ...(groups.length > 1 ? [{ label: g.account, heading: true, run: () => {} }] : []),
      ...g.targets.map((t) => ({ label: t.label, icon: "folder", run: () => void mail.moveMessage(uid, t.path, t.accountId) })),
    ]);
  });

  function openMoveMenu(event: MouseEvent) {
    mail.loadMissingFolders();
    const r = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4, label: tr("Move to folder", "Mover a carpeta"), items: [], live: true };
  }

  const folderName = $derived.by(() => {
    const loc = mail.activeLocation;
    if (!loc) return "";
    const f = (mail.folders[loc.accountId] ?? []).find((x) => x.path === loc.folder);
    return f ? folderLabel(f) : loc.folder;
  });

  function openMenu(event: MouseEvent, label: string, items: MenuItem[]) {
    const r = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4, label, items };
  }

  const markItems = $derived.by((): MenuItem[] => {
    const uid = mail.openUid;
    if (uid === null) return [];
    return [
      { label: tr("Mark as unread", "Marcar como no leído"), icon: "mail", run: () => void mail.setSeen(uid, false) },
      { label: summary?.flagged ? tr("Unflag", "Quitar destacado") : tr("Flag", "Destacar"), icon: "star", run: () => void mail.toggleFlag(uid) },
    ];
  });

  const moreItems = $derived.by((): MenuItem[] => [
    ...(spam.spam ? [{ label: tr("Report spam", "Es spam"), icon: "junk", disabled: !summary || mail.batchBusy || mail.specialBusy, run: () => mail.openUid !== null && void mail.reportSpam(true, [mail.openUid]) }] : []),
    ...(spam.notSpam ? [{ label: tr("Not spam", "No es spam"), icon: "junk", disabled: !summary || mail.batchBusy || mail.specialBusy, run: () => mail.openUid !== null && void mail.reportSpam(false, [mail.openUid]) }] : []),
    { label: tr("Print / Save PDF", "Imprimir / Guardar PDF"), icon: "download", disabled: !detail || actionBusy, run: () => void messageAction("print") },
    { label: tr("Export .eml", "Exportar .eml"), icon: "download", disabled: !detail || actionBusy, run: () => void messageAction("export") },
    { label: showOriginal ? tr("Show formatted", "Mostrar con formato") : tr("Show original", "Mostrar original"), icon: "mail", disabled: !detail, run: () => (showOriginal = !showOriginal) },
  ]);

  let chipMenu = $state<{ x: number; y: number; items: ContextItem[] } | null>(null);

  async function openAtt(a: AttachmentInfo) {
    if (!detail) return;
    await mail.openAttachment(detail.uid, a.index, a.size);
  }

  function showChipMenu(event: MouseEvent, a: AttachmentInfo) {
    event.preventDefault();
    chipMenu = {
      x: event.clientX,
      y: event.clientY,
      items: [
        { label: tr("Open", "Abrir"), icon: "paperclip", run: () => void openAtt(a) },
        { label: tr("Save…", "Guardar…"), icon: "download", run: () => void save(a) },
      ],
    };
  }

  /** A risky attachment waiting for the user's "Guardar igual". */
  let riskyPending = $state<{ att: AttachmentInfo; warning: RiskWarning } | null>(null);

  async function save(a: AttachmentInfo) {
    if (!detail) return;
    saving = a.index;
    try {
      let warning: RiskWarning | null = null;
      try {
        warning = riskWarning(await api.attachmentRisk(a.filename));
      } catch {
        warning = null; // the scan after saving still runs
      }
      if (warning) {
        riskyPending = { att: a, warning };
        return;
      }
      await mail.saveAttachment(detail.uid, a.index);
    } finally {
      saving = null;
    }
  }

  async function saveRisky() {
    const pending = riskyPending;
    riskyPending = null;
    if (!pending || !detail) return;
    saving = pending.att.index;
    await mail.saveAttachment(detail.uid, pending.att.index);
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
    {#if composing}
      <div class="toolbar cmd-slot" bind:this={cmdSlot} data-tauri-drag-region></div>
    {/if}
    <div class="toolbar" hidden={composing} role="toolbar" aria-label={tr("Message actions", "Acciones del mensaje")} data-tauri-drag-region>
      {#if showBackToList(view.pane)}
        <button class="tb back" type="button" title={tr("Back to list (Esc)", "Volver a la lista (Esc)")} onclick={() => mail.closeReader()}><span aria-hidden="true">←</span><span>{tr("Back", "Volver")}</span></button>
        <span class="sep" aria-hidden="true"></span>
      {/if}
      <button class="tb" type="button" title={tr("Reply (Ctrl+R)", "Responder (Ctrl+R)")} disabled={!detail} onclick={() => mail.startCompose("reply")}><Icon name="reply" size={17} /><span class="lbl">{tr("Reply", "Responder")}</span></button>
      <button class="tb" type="button" title={tr("Reply all (Ctrl+Shift+R)", "Responder a todos (Ctrl+Shift+R)")} disabled={!detail} onclick={() => mail.startCompose("replyAll")}><Icon name="replyAll" size={17} /><span class="lbl">{tr("Reply all", "Responder a todos")}</span></button>
      <button class="tb" type="button" title={tr("Forward (Ctrl+L)", "Reenviar (Ctrl+L)")} disabled={!detail} onclick={() => mail.startCompose("forward")}><Icon name="forward" size={17} /><span class="lbl">{tr("Forward", "Reenviar")}</span></button>
      <span class="sep" aria-hidden="true"></span>
      <button type="button" title={tr("Mark", "Marcar")} class={["tb", summary?.flagged && "active"]} aria-haspopup="menu" disabled={!summary} onclick={(e) => openMenu(e, tr("Mark", "Marcar"), markItems)}><Icon name="star" size={17} filled={!!summary?.flagged} /><span class="lbl">{tr("Mark", "Marcar")}</span></button>
      <button class="tb" type="button" title={tr("Archive", "Archivar")} disabled={!summary || mail.batchBusy || mail.specialBusy} onclick={() => mail.openUid !== null && mail.moveToSpecial("archive", [mail.openUid])}><Icon name="archive" size={17} /><span class="lbl">{tr("Archive", "Archivar")}</span></button>
      <button class="tb" type="button" title={tr("Move to folder", "Mover a carpeta")} aria-haspopup="menu" disabled={!summary || !moveTargets.length} onclick={openMoveMenu}><Icon name="move" size={17} /><span class="lbl">{tr("Move", "Mover")}</span></button>
      <button class="tb danger" type="button" title={tr("Delete (Del)", "Eliminar (Del)")} disabled={!summary} onclick={() => mail.openUid !== null && mail.requestDelete(mail.openUid, true)}><Icon name="trash" size={17} /><span class="lbl">{tr("Delete", "Eliminar")}</span></button>
      <button class="tb" type="button" title={tr("More actions", "Más acciones")} aria-label={tr("More actions", "Más acciones")} aria-haspopup="menu" disabled={!detail} onclick={(e) => openMenu(e, tr("More actions", "Más acciones"), moreItems)}><Icon name="more" size={17} /></button>
      <span class="grow" data-tauri-drag-region></span>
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
          <!-- While replying, the original lives under the reply (collapsed), so its own header and body step aside. -->
          {#if !composing}
          <h2 class="subject">{detail.subject || tr("(no subject)", "(sin asunto)")}</h2>
          <div class="meta">
            <div class="from-row">
              <SenderAvatar email={detail.from[0]?.email ?? ""} label={initials(detail.from[0])} background="hsl({avatarHue(detail.from[0])} 45% 42%)" size={40} />
              <div class="who">
                <div class="from-line">
                  <span class="from-name">{addressLabel(detail.from[0]) || tr("(unknown sender)", "(remitente desconocido)")}</span>
                  {#if detail.from[0]?.name}<span class="from-email">&lt;{detail.from[0].email}&gt;</span>{/if}
                </div>
                <dl class={["recipients", showAllRecipients && "all"]}>
                  {#if detail.to.length}<dt>{tr("to", "para")}</dt><dd>{people(detail.to)}</dd>{/if}
                  {#if detail.cc.length}<dt>Cc</dt><dd>{people(detail.cc)}</dd>{/if}
                  {#if detail.replyTo.length}<dt>{tr("Reply-To", "Responder a")}</dt><dd>{people(detail.replyTo)}</dd>{/if}
                </dl>
                {#if detail.to.length + detail.cc.length > 2}
                  <button class="toggle" type="button" onclick={() => (showAllRecipients = !showAllRecipients)}>
                    {showAllRecipients ? tr("Show less", "Mostrar menos") : tr("Show all recipients", "Mostrar todos los destinatarios")}
                  </button>
                {/if}
              </div>
              <div class="when">
                {#if folderName}<span class="badge">{folderName}</span>{/if}
                <time class="date num" datetime={detail.date ?? undefined}>{formatFullDate(detail.date)}</time>
              </div>
            </div>
          </div>

          {/if}

          <InlineComposer cmdTarget={cmdSlot} />

          {#if !composing}
          {#if detail.attachments.length}
            <ul class="attachments" aria-label={tr("Attachments", "Archivos adjuntos")}>
              {#each detail.attachments as a (a.index)}
                <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
                <li
                  role="group"
                  aria-label={a.filename}
                  tabindex="0"
                  title={tr("Double-click or use Open", "Doble clic o usa Abrir")}
                  ondblclick={() => void openAtt(a)}
                  onkeydown={(e) => { if (chipKeyOpens(e)) { e.preventDefault(); void openAtt(a); } }}
                  oncontextmenu={(e) => showChipMenu(e, a)}
                >
                  <Icon name="paperclip" size={14} />
                  <span class="att-name" title={displayAttachmentName(a.filename)}>{displayAttachmentName(a.filename) || tr("attachment", "archivo adjunto")}</span>
                  <span class="att-size num">{formatSize(a.size)}</span>
                  <button class="icon-btn small" type="button" aria-label={tr(`Open ${a.filename}`, `Abrir ${a.filename}`)} title={tr("Open", "Abrir")} onclick={() => void openAtt(a)}>
                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" /></svg>
                  </button>
                  <button class="icon-btn small" type="button" aria-label={tr(`Save ${a.filename}`, `Guardar ${a.filename}`)} title={tr("Save…", "Guardar…")} disabled={saving === a.index} onclick={() => void save(a)}>
                    {#if saving === a.index}<span class="spinner"></span>{:else}<Icon name="download" size={14} />{/if}
                  </button>
                </li>
              {/each}
            </ul>
          {/if}

          {#if chipMenu}
            <ContextMenu x={chipMenu.x} y={chipMenu.y} items={chipMenu.items} label={tr("Attachment actions", "Acciones del adjunto")} onclose={() => (chipMenu = null)} />
          {/if}

          {#if imagesBlocked}
            <div class="notice" role="status">
              <Icon name="imageOff" size={14} />
              {#if imagesOffered}
                <span class="notice-text">{tr("Remote images are blocked to protect your privacy.", "Las imágenes remotas están bloqueadas para proteger tu privacidad.")}</span>
                <button class="btn small" type="button" disabled={loadingImages} onclick={() => loadImages(false)}>{tr("Show images", "Mostrar imágenes")}</button>
                {#if senderEmail}
                  <button class="btn small" type="button" disabled={loadingImages} onclick={() => loadImages(true)}>{tr(`Always show from ${senderEmail}`, `Mostrar siempre las imágenes de ${senderEmail}`)}</button>
                {/if}
              {:else}
                <span class="notice-text">{tr("Remote images are never loaded in the Junk folder.", "Las imágenes remotas nunca se cargan en la carpeta de correo no deseado.")}</span>
              {/if}
            </div>
          {/if}

          <div class="body">
            {#if detail.html.trim() && !showOriginal && !junkImages}
              <MessageFrame html={detail.html} title={tr(`Message body: ${detail.subject}`, `Contenido del mensaje: ${detail.subject}`)} />
            {:else}
              <pre class="plain">{detail.text}</pre>
            {/if}
          </div>
          {/if}
        </article>
      {/if}
    </div>
  {/if}
</section>

{#if riskyPending}
  {@const w = riskyPending.warning}
  <ConfirmDialog
    title={tr(w.title.en, w.title.es)}
    message={tr(w.message.en, w.message.es)}
    confirmLabel={tr(w.confirm.en, w.confirm.es)}
    danger
    onconfirm={() => void saveRisky()}
    oncancel={() => (riskyPending = null)}
  />
{/if}

<!-- With the reading pane hidden the list is not on screen, so the reader asks itself. -->
{#if mail.pendingDelete && view.pane === "hidden"}
  {@const text = permanentDeleteText(mail.pendingDelete.length)}
  <ConfirmDialog
    title={tr(text.title.en, text.title.es)}
    message={tr(text.message.en, text.message.es)}
    confirmLabel={tr(text.confirm.en, text.confirm.es)}
    danger
    onconfirm={() => void mail.confirmDelete()}
    oncancel={() => (mail.pendingDelete = null)}
  />
{/if}

{#if menu}
  <Menu x={menu.x} y={menu.y} label={menu.label} items={menu.live ? moveTargets : menu.items} onclose={() => (menu = null)} />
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
  .toolbar {
    container-type: inline-size;
  }
  .toolbar[hidden] {
    display: none;
  }
  .tb {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 32px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    white-space: nowrap;
  }
  .tb:hover:not(:disabled) {
    background: var(--surface-sunken);
    color: var(--text-primary);
  }
  .tb:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: -2px;
  }
  .tb:disabled {
    opacity: 0.45;
  }
  .tb.active {
    color: var(--status-warning);
  }
  .tb.danger:hover:not(:disabled) {
    color: var(--status-danger);
  }
  @container (max-width: 760px) {
    .lbl {
      display: none;
    }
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
  .scroll {
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden;
  }
  article {
    padding: var(--space-5) 28px var(--space-8);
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
  .from-row {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
  }
  .who {
    flex: 1;
    min-width: 0;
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
  .when {
    flex: none;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 4px;
  }
  .badge {
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 1px 8px;
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
    color: var(--text-secondary);
    font-size: var(--text-xs, 11px);
  }
  .date {
    font-size: var(--text-sm);
    color: var(--text-secondary);
    white-space: nowrap;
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
  .attachments li:focus-visible {
    outline: 2px solid var(--accent, currentColor);
    outline-offset: 1px;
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
    max-width: 90ch;
  }
  :global(:root[data-theme="dark"]) .plain {
    color: #172033;
  }
  .loading {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: var(--space-6) 28px;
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
