<script lang="ts">
  import { addressLabel, folderLabel, formatAddress, formatFullDate, formatSize } from "#lib/format";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { mail } from "#lib/store.svelte";
  import { t } from "#lib/i18n";
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { printDocument, printMessage } from "#lib/message-actions";
  import { toasts } from "#lib/toast.svelte";
  import type { Address } from "#lib/types";
  import { view } from "#lib/view.svelte";
  import { theme } from "#lib/theme.svelte";
  import { showBackToList } from "#lib/list-actions";
  import { canOfferImages, spamActions } from "#lib/spam";
  import { moveGroups } from "#lib/move-targets";
  import Icon from "./Icon.svelte";
  import { fitToolbar, measureToolbar, menuItemsFor, type ToolbarAction } from "./toolbar-overflow";
  import { untrack } from "svelte";
  import { chipKeyOpens } from "#lib/attachment-open";
  import { displayAttachmentName } from "#lib/attachment-risk";
  import { refOf, type AttachmentInfo, type MessageRef } from "#lib/types";
  import ConversationReader from "./ConversationReader.svelte";
  import CalendarInvitationCard from "./CalendarInvitationCard.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import MessageFrame from "./MessageFrame.svelte";
  import InlineComposer from "./InlineComposer.svelte";
  import { avatarHue, initials } from "#lib/reader-avatar";
  import SenderAvatar from "./SenderAvatar.svelte";
  import SenderBadge from "./SenderBadge.svelte";
  import TrackerNote from "./TrackerNote.svelte";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { subscriptionsUi } from "#lib/stores/subscriptions.svelte";

  const detail = $derived(mail.reader.detail);
  const summary = $derived(mail.list.find(mail.reader.openKey));
  // The header is the list row until the detail arrives; the detail then supplies the same fields.
  const head = $derived(detail ?? (mail.reader.detailLoading ? summary : undefined));
  const headFrom = $derived(head?.from[0] ? contacts.resolveAddress(head.from[0]) : undefined);
  // The sender's contact photo, fetched only for a verified sender (SenderAvatar shows it under the same rule).
  let headPhoto = $state<string | null>(null);
  $effect(() => {
    const email = headFrom?.email ?? "";
    const verified = summary?.senderVerified ?? false;
    let live = true;
    headPhoto = null;
    if (email && verified) void contacts.photoForEmail(email).then((found) => { if (live) headPhoto = found; });
    return () => { live = false; };
  });
  const imagesBlocked = $derived(detail?.remoteImages === "blocked");
  const openRole = $derived.by(() => {
    const loc = mail.activeLocation;
    return loc ? mail.folderRole(loc.accountId, loc.folder) : null;
  });
  const imagesOffered = $derived(canOfferImages(openRole));
  const spam = $derived(spamActions([openRole]));
  // Defensive: a body fetched with images allowed is never drawn for a Junk folder.
  const junkImages = $derived(openRole === "junk" && detail?.remoteImages === "shown");
  const inJunk = $derived(openRole === "junk");
  const senderState = $derived(detail?.senderState ?? summary?.senderState);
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
  const composing = $derived(!!detail && mail.composer.inlineOpen);
  let showAllRecipients = $state(false);
  let menu = $state<{ x: number; y: number; label: string; items: MenuItem[]; live?: "move" | "more" } | null>(null);
  let showOriginal = $state(false);
  let showOriginalColours = $state(false);
  let saving = $state<number | null>(null);
  let conversationMembers = $state<MessageRef[] | null>(null);
  let membersToken = 0;

  $effect(() => {
    void mail.reader.openKey;
    showAllRecipients = false;
    menu = null;
    showOriginal = false;
    showOriginalColours = false;
  });

  $effect(() => {
    const enabled = mail.prefs.conversations;
    const ref = mail.reader.openRef;
    const token = ++membersToken;
    conversationMembers = null;
    if (!enabled || !ref || typeof api.conversationMembers !== "function") return;
    void api.conversationMembers(ref, true).then(
      (members) => {
        if (token === membersToken) conversationMembers = members;
      },
      () => {
        if (token === membersToken) conversationMembers = null;
      },
    );
  });

  const isConversationView = $derived(
    mail.prefs.conversations && !!mail.reader.openRef && !!conversationMembers && conversationMembers.length > 1,
  );

  const showDarkMailToggle = $derived(
    theme.resolved.scheme === "dark" && theme.darkMessages && !!detail?.html.trim() && !showOriginal && !junkImages,
  );
  const mailUsesLightSheet = $derived(showOriginal || showOriginalColours || !theme.darkMessages);

  const moveTargets = $derived.by((): MenuItem[] => {
    const loc = mail.activeLocation;
    const key = mail.reader.openKey;
    if (!loc || key === null) return [];
    // Folders of every account, grouped by account (a heading only when there are several).
    const groups = moveGroups(mail.accounts.items, mail.accounts.folders, { accountId: loc.accountId, folder: loc.folder });
    if (!groups.length) return [{ label: t("common.loadingFolders"), disabled: true, run: () => {} }];
    return groups.flatMap((g): MenuItem[] => [
      ...(groups.length > 1 ? [{ label: g.account, heading: true, run: () => {} }] : []),
      ...g.targets.map((t) => ({ label: t.label, icon: "folder", run: () => void mail.moveSelected(t.accountId, t.path, [key]) })),
    ]);
  });

  function openMoveMenu(event: MouseEvent) {
    mail.loadMissingFolders();
    const r = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4, label: t("reader.moveToFolder"), items: [], live: "move" };
  }

  /** "···" stays live: its Move submenu fills in as the other accounts' folders load. */
  function openMoreMenu(event: MouseEvent) {
    mail.loadMissingFolders();
    const r = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4, label: t("common.moreActions"), items: [], live: "more" };
  }

  const folderName = $derived.by(() => {
    const loc = mail.activeLocation;
    if (!loc) return "";
    const f = (mail.accounts.folders[loc.accountId] ?? []).find((x) => x.path === loc.folder);
    return f ? folderLabel(f) : loc.folder;
  });

  function openMenu(event: MouseEvent, label: string, items: MenuItem[]) {
    const r = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4, label, items };
  }

  const markItems = $derived.by((): MenuItem[] => {
    const key = mail.reader.openKey;
    if (key === null) return [];
    return [
      { label: t("common.markAsUnread"), icon: "mail", run: () => void mail.setSeen([key], false) },
      { label: summary?.flagged ? t("reader.unflag") : t("reader.flag"), icon: "star", run: () => void mail.toggleFlagged([key]) },
    ];
  });

  /**
   * Every message action, in priority order. The bar holds the everyday ones; `menuOnly` ones always live in "···",
   * grouped and spelled out, so two actions never share an unlabelled icon. When narrow, the bar folds from the end too.
   * Fit uses the measured bar width (see the effect below), not a breakpoint.
   */
  const actions = $derived.by((): ToolbarAction[] => {
    const busy = mail.selection.batchBusy || mail.selection.specialBusy;
    const spamAction: ToolbarAction[] = spam.spam
      ? [{ id: "spam", label: t("reader.reportSpam"), icon: "junk", disabled: !summary || busy, run: () => mail.reader.openKey !== null && void mail.reportSpam(true, [mail.reader.openKey]) }]
      : spam.notSpam
        ? [{ id: "spam", label: t("common.notSpam"), icon: "junk", disabled: !summary || busy, run: () => mail.reader.openKey !== null && void mail.reportSpam(false, [mail.reader.openKey]) }]
        : [];
    return [
      { id: "reply", label: t("compose.title.reply"), title: t("reader.replyTitle"), labelled: true, icon: "reply", disabled: !detail, run: () => mail.startCompose("reply") },
      { id: "archive", label: t("common.archive"), labelled: true, icon: "archive", disabled: !summary || busy, run: () => mail.reader.openKey !== null && void mail.moveToSpecial("archive", [mail.reader.openKey]) },
      { id: "delete", label: t("common.delete"), title: t("common.deleteShortcut"), labelled: true, icon: "trash", danger: true, disabled: !summary, run: () => mail.reader.openKey !== null && mail.requestDelete([mail.reader.openKey]) },
      // The star stays on the bar only while the message is flagged: there it is a status, not one more button.
      { id: "mark", menuOnly: !summary?.flagged, label: t("reader.mark"), icon: "star", filled: !!summary?.flagged, active: !!summary?.flagged, disabled: !summary, open: (e) => openMenu(e, t("reader.mark"), markItems), submenu: markItems },
      { id: "replyAll", menuOnly: true, label: t("compose.title.replyAll"), title: t("reader.replyAllTitle"), icon: "replyAll", disabled: !detail, run: () => mail.startCompose("replyAll") },
      { id: "forward", menuOnly: true, label: t("compose.title.forward"), title: t("reader.forwardTitle"), icon: "forward", disabled: !detail, run: () => mail.startCompose("forward") },
      { id: "move", menuOnly: true, startsGroup: true, label: t("common.move"), menuLabel: t("reader.moveToFolder"), title: t("reader.moveToFolder"), icon: "move", disabled: !summary || !moveTargets.length, open: openMoveMenu, submenu: moveTargets },
      ...spamAction.map((a) => ({ ...a, menuOnly: true })),
      { id: "print", menuOnly: true, startsGroup: true, label: t("reader.printPdf"), icon: "printer", disabled: !detail || actionBusy, run: () => void messageAction("print") },
      { id: "export", menuOnly: true, label: t("reader.exportEml"), icon: "exportFile", disabled: !detail || actionBusy, run: () => void messageAction("export") },
      { id: "showOriginal", menuOnly: true, label: t("reader.showOriginal"), menuLabel: showOriginal ? t("reader.showFormatted") : t("reader.showOriginal"), icon: "code", disabled: !detail, pressed: showOriginal, run: () => (showOriginal = !showOriginal) },
      {
        id: "blockSender",
        menuOnly: true,
        startsGroup: true,
        label: t("subscriptions.block"),
        icon: "junk",
        disabled: !detail || !senderEmail,
        run: () => {
          const loc = mail.activeLocation;
          if (loc && senderEmail) void subscriptionsUi.blockSender(loc.accountId, senderEmail);
        },
      },
      {
        id: "moveAllFromSender",
        menuOnly: true,
        label: t("subscriptions.moveAll"),
        icon: "move",
        disabled: !detail || !senderEmail || subscriptionsUi.sweepSearching,
        run: () => {
          const loc = mail.activeLocation;
          if (loc && senderEmail) void subscriptionsUi.requestSweep(loc.accountId, senderEmail, loc.folder, "move");
        },
      },
      {
        id: "deleteAllFromSender",
        menuOnly: true,
        label: t("subscriptions.deleteAll"),
        icon: "trash",
        danger: true,
        disabled: !detail || !senderEmail || subscriptionsUi.sweepSearching,
        run: () => {
          const loc = mail.activeLocation;
          if (loc && senderEmail) void subscriptionsUi.requestSweep(loc.accountId, senderEmail, loc.folder, "delete");
        },
      },
    ];
  });

  let barWidth = $state(0);
  let toolbarEl = $state<HTMLElement | null>(null);
  /** Free width for the actions, and each action's last measured width (folded ones keep theirs). */
  let budget = $state(Infinity);
  let widths = $state<Record<string, number>>({});
  // Unmeasured (0 px, e.g. before layout): show everything rather than folding on no information.
  const fit = $derived(fitToolbar(actions, widths, barWidth > 0 ? budget : Infinity));
  const moreItems = $derived(menuItemsFor(fit.folded));

  // Re-measure when the bar changes size or its fixed items change. Reads of the measurements are untracked so this does not loop.
  $effect(() => {
    void barWidth;
    void composing;
    void showDarkMailToggle;
    void mail.reader.openKey;
    const bar = toolbarEl;
    if (!bar) return;
    untrack(() => {
      const measured = measureToolbar(bar);
      budget = measured.budget;
      widths = { ...widths, ...measured.widths };
    });
  });

  let chipMenu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);

  async function openAtt(a: AttachmentInfo) {
    if (!detail) return;
    await mail.openAttachment(refOf(detail), a.index, a.size);
  }

  function showChipMenu(event: MouseEvent, a: AttachmentInfo) {
    event.preventDefault();
    chipMenu = {
      x: event.clientX,
      y: event.clientY,
      items: [
        { label: t("common.open"), icon: "paperclip", run: () => void openAtt(a) },
        { label: t("common.saveEllipsis"), icon: "download", run: () => void save(a) },
      ],
    };
  }

  /** The backend classifies the name chosen in the save dialog and asks before writing a risky file. */
  async function save(a: AttachmentInfo) {
    if (!detail) return;
    saving = a.index;
    try {
      await mail.saveAttachment(refOf(detail), a.index);
    } finally {
      saving = null;
    }
  }

  let actionBusy = $state(false);

  async function messageAction(action: "print" | "export") {
    const ref = detail ? refOf(detail) : undefined;
    if (!ref || actionBusy) return;
    actionBusy = true;
    try {
      if (action === "print") await printMessage(ref, api.getPrintMessage, printDocument);
      else {
        const path = await api.exportMessage(ref);
        if (path) toasts.success(t("mail.reader.attachmentSaved", { path }));
      }
    } catch (e) {
      toasts.error(t(action === "print" ? "reader.printFailed" : "reader.exportFailed", { reason: userMessage(e) }));
    } finally { actionBusy = false; }
  }

</script>

{#snippet people(list: Address[])}
  {#each list as entry, i (i)}{@const resolved = contacts.resolveAddress(entry)}{#if i}, {/if}<button class="person" type="button" onclick={(e) => contacts.openCard(entry, e.currentTarget as HTMLElement, e.detail === 0)}>{formatAddress(resolved)}</button>{/each}
{/snippet}

<section class="reader" aria-label={t("reader.section")}>
  {#if mail.reader.openKey === null}
    <!-- No toolbar without a message: this strip keeps the top edge a title bar (drag, double-click maximize). -->
    <div class="drag-strip" data-tauri-drag-region></div>
    <div class="empty">
      <Icon name="mail" size={28} />
      <p>{t("reader.empty")}</p>
      <ul class="keys" aria-label={t("reader.shortcutsLabel")}>
        <li><kbd>J</kbd> <kbd>K</kbd> {t("reader.shortcut.move")}</li>
        <li><kbd>Enter</kbd> {t("reader.shortcut.open")}</li>
        <li><kbd>Ctrl</kbd>+<kbd>N</kbd> {t("reader.shortcut.compose")}</li>
        <li><kbd>Ctrl</kbd>+<kbd>K</kbd> {t("reader.shortcut.contacts")}</li>
        <li><kbd>?</kbd> {t("reader.shortcut.all")}</li>
      </ul>
    </div>
  {:else}
    {#if composing}
      <div class="toolbar cmd-slot" bind:this={cmdSlot} data-tauri-drag-region></div>
    {/if}
    <div class="toolbar" hidden={composing} role="toolbar" aria-label={t("reader.toolbar")} data-tauri-drag-region bind:clientWidth={barWidth} bind:this={toolbarEl}>
      {#if showBackToList(view.pane)}
        <button class="tb back" type="button" title={t("reader.backTitle")} onclick={() => mail.closeReader()}><span aria-hidden="true">←</span><span>{t("reader.back")}</span></button>
        <span class="sep" aria-hidden="true"></span>
      {/if}
      {#each fit.visible as a (a.id)}
        {#if a.separator}
          <span class="sep" data-divider aria-hidden="true"></span>
        {:else}
          <button
            type="button"
            data-action={a.id}
            class={["tb", a.danger && "danger", (a.active || a.pressed) && "active"]}
            title={a.title ?? a.label}
            aria-label={a.labelled ? undefined : a.label}
            aria-haspopup={a.open ? "menu" : undefined}
            aria-pressed={a.pressed}
            disabled={a.disabled}
            onclick={(e) => (a.open ? a.open(e) : a.run?.())}
          ><Icon name={a.icon} size={17} filled={a.filled} />{#if a.labelled}<span class="lbl">{a.label}</span>{/if}</button>
        {/if}
      {/each}
      {#if showDarkMailToggle}
        <button class={["tb", showOriginalColours && "active"]} type="button" title={t("reader.originalColours")} aria-label={t("reader.originalColours")} aria-pressed={showOriginalColours} onclick={() => (showOriginalColours = !showOriginalColours)}><Icon name="sun" size={17} /></button>
      {/if}
      {#if fit.folded.length}
        <button class="tb" type="button" data-more title={t("common.moreActions")} aria-label={t("common.moreActions")} aria-haspopup="menu" disabled={!detail} onclick={openMoreMenu}><Icon name="more" size={17} /><span class="lbl">{t("common.more")}</span></button>
      {/if}
      <span class="grow" data-grow data-tauri-drag-region></span>
    </div>

    <div class="scroll" use:scrollEdge>
      {#if mail.reader.detailError && !mail.reader.detailLoading}
        <div class="error" role="alert">
          <Icon name="alert" size={22} />
          <p class="title">{t("reader.openErrorTitle")}</p>
          <p class="detail">{mail.reader.detailError}</p>
          <button class="btn" type="button" onclick={() => mail.reader.openKey !== null && mail.open(mail.reader.openKey)}>{t("reader.tryAgain")}</button>
        </div>
      {:else if isConversationView && conversationMembers && mail.reader.openRef}
        <ConversationReader
          members={conversationMembers}
          anchorRef={mail.reader.openRef}
          anchorDetail={detail}
          anchorLoading={mail.reader.detailLoading}
          {summary}
          {folderName}
          {imagesOffered}
          {junkImages}
          {showOriginal}
          {showOriginalColours}
          {cmdSlot}
          onloadImages={loadImages}
        />
      {:else if head || mail.reader.detailLoading}
        <article>
          <!-- While replying, the original lives under the reply (collapsed), so its own header and body step aside. -->
          {#if head && !composing}
          <h2 class="subject">{head.subject || t("message.noSubject")}</h2>
          <div class="meta">
            <div class="from-row">
              <SenderAvatar email={headFrom?.email ?? ""} verified={summary?.senderVerified ?? false} label={initials(headFrom)} background="hsl({avatarHue(headFrom)} 45% 42%)" size={40} photo={headPhoto} />
              <div class="who">
                <div class="from-line">
                  {#if headFrom}
                    <button class="from-name" type="button" onclick={(e) => contacts.openCard(headFrom, e.currentTarget as HTMLElement, e.detail === 0)}>{addressLabel(headFrom) || t("common.unknownSender")}</button>
                  {:else}
                    <span class="from-name">{t("common.unknownSender")}</span>
                  {/if}
                  {#if headFrom?.name}<span class="from-email">&lt;{headFrom.email}&gt;</span>{/if}
                  <SenderBadge state={senderState} {inJunk} mode="inline" />
                  {#if detail?.unsubscribe && mail.reader.openRef}
                    <button
                      class="unsub-btn"
                      type="button"
                      onclick={() =>
                        detail?.unsubscribe &&
                        mail.reader.openRef &&
                        subscriptionsUi.requestUnsubscribe(
                          detail.unsubscribe,
                          mail.reader.openRef,
                          addressLabel(headFrom) || senderEmail,
                          senderEmail,
                          inJunk,
                        )}
                    >
                      {t("subscriptions.unsubscribe")}
                    </button>
                  {/if}
                </div>
                {#if detail}
                <dl class={["recipients", showAllRecipients && "all"]}>
                  {#if detail.to.length}<dt>{t("reader.to")}</dt><dd>{@render people(detail.to)}</dd>{/if}
                  {#if detail.cc.length}<dt>Cc</dt><dd>{@render people(detail.cc)}</dd>{/if}
                  {#if detail.replyTo.length}<dt>{t("reader.replyTo")}</dt><dd>{@render people(detail.replyTo)}</dd>{/if}
                </dl>
                {#if detail.to.length + detail.cc.length > 2}
                  <button class="toggle" type="button" onclick={() => (showAllRecipients = !showAllRecipients)}>
                    {showAllRecipients ? t("common.showLess") : t("reader.showAllRecipients")}
                  </button>
                {/if}
                {:else}
                  <div class="recipients-slot" aria-hidden="true"></div>
                {/if}
              </div>
              <div class="when">
                {#if folderName}<span class="badge">{folderName}</span>{/if}
                <time class="date num" datetime={head?.date ?? undefined}>{formatFullDate(head?.date ?? null)}</time>
              </div>
            </div>
            <SenderBadge state={senderState} {inJunk} mode="banner" />
          </div>

          {/if}

          {#if mail.composer.inlineOpen && mail.composer.draft}
            {#key mail.composer.draft}
              <InlineComposer draft={mail.composer.draft} cmdTarget={cmdSlot} />
            {/key}
          {/if}

          {#if !detail}
            <div class="loading" aria-busy="true" aria-label={t("reader.loading")}>
              {#each [92, 85, 96, 70, 40] as w, i (i)}<span class="skeleton" style:width="{w}%"></span>{/each}
            </div>
          {:else if !composing}
          {#if detail.attachments.length}
            <ul class="attachments" aria-label={t("common.attachments")}>
              {#each detail.attachments as a (a.index)}
                <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -- the attachment chip is a focusable group so Enter/Space open it and Shift+F10 shows its menu -->
                <li
                  role="group"
                  aria-label={a.filename}
                  tabindex="0"
                  title={t("reader.attachmentHint")}
                  ondblclick={() => void openAtt(a)}
                  onkeydown={(e) => { if (chipKeyOpens(e)) { e.preventDefault(); void openAtt(a); } }}
                  oncontextmenu={(e) => showChipMenu(e, a)}
                >
                  <Icon name="paperclip" size={14} />
                  <span class="att-name" title={displayAttachmentName(a.filename)}>{displayAttachmentName(a.filename) || t("reader.attachmentFallback")}</span>
                  <span class="att-size num">{formatSize(a.size)}</span>
                  <button class="icon-btn small" type="button" aria-label={t("reader.openAttachment", { name: a.filename })} title={t("common.open")} onclick={() => void openAtt(a)}>
                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" /></svg>
                  </button>
                  <button class="icon-btn small" type="button" aria-label={t("reader.saveAttachment", { name: a.filename })} title={t("common.saveEllipsis")} disabled={saving === a.index} onclick={() => void save(a)}>
                    {#if saving === a.index}<span class="spinner"></span>{:else}<Icon name="download" size={14} />{/if}
                  </button>
                </li>
              {/each}
            </ul>
          {/if}

          {#if chipMenu}
            <Menu x={chipMenu.x} y={chipMenu.y} items={chipMenu.items} label={t("reader.attachmentActions")} onclose={() => (chipMenu = null)} />
          {/if}

          {#if imagesBlocked}
            <div class="notice" role="status">
              <div class="notice-lead">
                <Icon name="imageOff" size={15} />
                <span class="notice-text">{imagesOffered ? t("reader.imagesBlocked") : t("reader.imagesJunkBlocked")}</span>
              </div>
              {#if imagesOffered}
                <div class="notice-actions">
                  <button class="btn small" type="button" disabled={loadingImages} onclick={() => loadImages(false)}>{t("common.showImages")}</button>
                  {#if senderEmail}
                    <button class="btn small" type="button" disabled={loadingImages} onclick={() => loadImages(true)}>{t("reader.alwaysShowFrom", { email: senderEmail })}</button>
                  {/if}
                </div>
              {/if}
            </div>
          {/if}

          <TrackerNote count={detail.trackersBlocked} imagesShown={detail.remoteImages === "shown" && !junkImages} />

          {#if detail.calendarInvitation}
            <CalendarInvitationCard
              invitation={detail.calendarInvitation}
              accountId={detail.accountId}
              accountEmail={mail.accounts.items.find((a) => a.id === detail.accountId)?.email}
              messageId={detail.messageId}
              source={refOf(detail)}
            />
          {/if}

          <div class={["body", mailUsesLightSheet && "light-sheet"]}>
            {#if detail.html.trim() && !showOriginal && !junkImages}
              <MessageFrame html={detail.html} title={t("reader.bodyTitle", { subject: detail.subject })} originalColours={showOriginalColours} />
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


{#if menu}
  <Menu x={menu.x} y={menu.y} label={menu.label} items={menu.live === "more" ? moreItems : menu.live === "move" ? moveTargets : menu.items} onclose={() => (menu = null)} />
{/if}

<style>
  .reader {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    background: var(--canvas-content);
    border-radius: var(--radius-pane);
    box-shadow: var(--pane-shadow);
    overflow: hidden;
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
    text-align: center;
  }
  .empty {
    padding: var(--space-4) var(--space-6);
  }
  .drag-strip {
    flex: none;
    height: 52px;
  }
  .keys {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-1) var(--space-4);
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: var(--text-sm);
    color: var(--text-disabled);
  }
  .keys li {
    white-space: nowrap;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: var(--space-3) var(--space-3) var(--space-2) var(--space-4);
    min-height: 52px;
    border-bottom: 1px solid var(--border-subtle);
    overflow: hidden;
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
    justify-content: center;
    gap: 6px;
    min-width: 30px;
    min-height: 30px;
    padding: 0 9px;
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    font-weight: 500;
    white-space: nowrap;
    transition:
      background-color var(--dur-fast) var(--ease),
      border-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease),
      transform var(--dur-fast) var(--ease);
  }
  .tb:hover:not(:disabled) {
    background: var(--action-quiet-hover);
    border-color: var(--border-subtle);
    color: var(--text-primary);
  }
  .tb:active:not(:disabled) {
    transform: scale(0.96);
  }
  .tb:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: -2px;
  }
  .tb:disabled {
    opacity: 0.45;
  }
  .tb.active {
    background: var(--selection-rest);
    border-color: var(--border-subtle);
    color: var(--data-flagged);
  }
  .tb.danger:hover:not(:disabled) {
    background: var(--status-danger-bg);
    border-color: var(--status-danger-border);
    color: var(--status-danger);
  }
  .tb[data-more] {
    color: var(--text-primary);
  }
  @container (max-width: 400px) {
    .lbl {
      display: none;
    }
    .tb {
      padding: 0 6px;
    }
  }
  .sep {
    flex: none;
    width: 1px;
    height: 16px;
    margin: 0 4px;
    background: var(--border-default);
  }
  .grow {
    flex: 1;
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden;
    margin-bottom: var(--radius-pane, 0px);
    --scroll-fade-bg: var(--surface-base);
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
    font: inherit;
    font-weight: 600;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }
  .person {
    font: inherit;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    text-align: left;
    overflow-wrap: anywhere;
    cursor: pointer;
  }
  .person:hover {
    text-decoration: underline;
  }
  .from-name:hover {
    text-decoration: underline;
  }
  .unsub-btn {
    margin-left: var(--space-1);
    padding: 1px var(--space-2);
    font-size: var(--text-xs);
    color: var(--text-secondary);
    background: var(--surface-subtle);
    border: 1px solid var(--border-subtle);
    border-radius: 999px;
    cursor: pointer;
  }
  .unsub-btn:hover {
    color: var(--text-primary);
    border-color: var(--border-default);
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
    outline: 2px solid var(--border-focus);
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
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 12px;
    margin: var(--space-3) 0 0;
    padding: 8px 12px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--status-warning-bg);
    color: var(--status-warning);
    font-size: var(--text-sm);
  }
  .notice-lead {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1 1 200px;
  }
  .notice-lead :global(svg) {
    flex: none;
  }
  .notice-text {
    min-width: 0;
    line-height: 1.35;
  }
  .notice-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    margin-inline-start: auto;
    max-width: 100%;
  }
  .btn.small {
    min-height: 26px;
    padding: 3px 10px;
    border-radius: var(--radius-md);
    font-size: var(--text-sm);
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .body {
    margin-top: var(--space-4);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  /* Keep the light sheet in dark themes only when showing original colours, raw text, or when dark messages are turned off. */
  :global(:root[data-theme="dark"]) .body.light-sheet {
    background: var(--mail-sheet-bg);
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
  :global(:root[data-theme="dark"]) .body.light-sheet .plain {
    color: var(--mail-sheet-text);
  }
  .loading {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: var(--space-4);
  }
  .loading .skeleton {
    display: block;
    height: 11px;
  }
  /* Reserves the recipients line while the detail loads, so filling it in does not move the body. */
  .recipients-slot {
    height: 20px;
    height: 1lh;
    margin-top: 6px;
    font-size: var(--text-sm);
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
