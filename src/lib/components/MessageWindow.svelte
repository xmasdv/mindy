<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { api } from "#lib/api";
  import { chipKeyOpens } from "#lib/attachment-open";
  import { displayAttachmentName } from "#lib/attachment-risk";
  import { OPEN_PROGRESS_BYTES } from "#lib/attachment-open";
  import { errorKind, userMessage } from "#lib/errors";
  import { addressLabel, folderLabel, formatAddress, formatFullDate, formatSize } from "#lib/format";
  import { t, tp } from "#lib/i18n";
  import { printDocument, printMessage } from "#lib/message-actions";
  import { notifyMailChanged } from "#lib/message-windows";
  import { crossMoveSummaryText, emptyTally, moveGroups, tallyResults } from "#lib/move-targets";
  import { avatarHue, initials } from "#lib/reader-avatar";
  import { canOfferImages, spamActions } from "#lib/spam";
  import { mail } from "#lib/store.svelte";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { theme } from "#lib/theme.svelte";
  import { toasts } from "#lib/toast.svelte";
  import { refOf, type Address, type AttachmentInfo, type MessageDetail, type MessageRef } from "#lib/types";
  import CalendarInvitationCard from "./CalendarInvitationCard.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import MessageFrame from "./MessageFrame.svelte";
  import { fitToolbar, measureToolbar, menuItemsFor, type ToolbarAction } from "./toolbar-overflow";
  import SenderAvatar from "./SenderAvatar.svelte";
  import SenderBadge from "./SenderBadge.svelte";
  import SpecialFoldersDialog from "./SpecialFoldersDialog.svelte";
  import TrackerNote from "./TrackerNote.svelte";

  interface Props {
    ref?: MessageRef;
    localEmlId?: string;
    onclose: () => void;
  }
  let { ref, localEmlId, onclose }: Props = $props();

  const isLocalEml = $derived(!!localEmlId);
  let localFileName = $state("");
  let closedLocal = false;

  let detail = $state<MessageDetail | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let flagged = $state(false);
  let seen = $state(true);
  let showAllRecipients = $state(false);
  let showOriginal = $state(false);
  let showOriginalColours = $state(false);
  let loadingImages = $state(false);
  let actionBusy = $state(false);
  let saving = $state<number | null>(null);
  let menu = $state<{ x: number; y: number; label: string; items: MenuItem[]; live?: "move" | "more" } | null>(null);
  let chipMenu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  let confirmPermanent = $state(false);
  let specialRetry = $state<"archive" | "trash" | null>(null);
  let readTimer: ReturnType<typeof setTimeout> | undefined;
  let alive = true;


  const openRole = $derived(ref ? mail.folderRole(ref.accountId, ref.folder) : null);
  const folderName = $derived.by(() => {
    if (isLocalEml) return localFileName;
    if (!ref) return "";
    const f = (mail.accounts.folders[ref.accountId] ?? []).find((x) => x.path === ref.folder);
    return f ? folderLabel(f) : ref.folder;
  });

  const headFrom = $derived(detail?.from[0] ? contacts.resolveAddress(detail.from[0]) : undefined);
  const imagesBlocked = $derived(detail?.remoteImages === "blocked");
  const imagesOffered = $derived(!isLocalEml && canOfferImages(openRole));
  const spam = $derived(spamActions([openRole]));
  const inJunk = $derived(!isLocalEml && openRole === "junk");
  const junkImages = $derived(inJunk && detail?.remoteImages === "shown");
  const senderEmail = $derived(detail?.from[0]?.email ?? "");
  const showDarkMailToggle = $derived(
    theme.resolved.scheme === "dark" && theme.darkMessages && !!detail?.html.trim() && !showOriginal && !junkImages,
  );
  const mailUsesLightSheet = $derived(showOriginal || showOriginalColours || !theme.darkMessages);

  const moveTargets = $derived.by((): MenuItem[] => {
    if (!ref) return [];
    const groups = moveGroups(mail.accounts.items, mail.accounts.folders, { accountId: ref.accountId, folder: ref.folder });
    if (!groups.length) return [{ label: t("common.loadingFolders"), disabled: true, run: () => {} }];
    return groups.flatMap((g): MenuItem[] => [
      ...(groups.length > 1 ? [{ label: g.account, heading: true, run: () => {} }] : []),
      ...g.targets.map((target) => ({
        label: target.label,
        icon: "folder" as const,
        run: () => void moveTo(target.accountId, target.path),
      })),
    ]);
  });

  function releaseLocalEml() {
    if (!localEmlId || closedLocal) return;
    closedLocal = true;
    void api.closeLocalEml(localEmlId).catch(() => {});
  }

  async function loadLocalEml(id: string) {
    loading = !detail;
    error = null;
    try {
      const fetched = await api.getLocalEml(id);
      if (!alive) return;
      localFileName = fetched.fileName;
      detail = fetched.message;
      document.title = fetched.message.subject ? `${fetched.message.subject} — Mindy` : `${fetched.fileName} — Mindy`;
    } catch (e) {
      if (!alive) return;
      error = userMessage(e);
    } finally {
      if (alive) loading = false;
    }
  }

  async function keepUnread() {
    if (!ref) return;
    try {
      await api.setFlag([ref], "seen", false);
      if (!alive || seen) return;
      scheduleRead();
    } catch (e) {
      seen = true;
      toasts.error(t("mail.reader.keepUnreadFailed", { reason: userMessage(e) }));
      void notifyMailChanged(ref.accountId, ref.folder);
    }
  }

  function scheduleRead() {
    clearTimeout(readTimer);
    if (!ref || mail.prefs.reading.mode !== "delay") return;
    const currentRef = ref;
    readTimer = setTimeout(() => {
      if (!alive || seen) return;
      void api.setFlag([currentRef], "seen", true).then(
        () => {
          if (!alive) return;
          seen = true;
          void notifyMailChanged(currentRef.accountId, currentRef.folder);
        },
        (e) => toasts.error(t("mail.actions.markReadFailed", { reason: userMessage(e) })),
      );
    }, mail.prefs.reading.seconds * 1000);
  }

  async function loadMessage(allowRemoteImages = false) {
    if (!ref) return;
    loading = !detail;
    error = null;
    try {
      const fetched = await api.getMessage(ref, allowRemoteImages);
      detail = fetched;
      document.title = fetched.subject ? `${fetched.subject} — Mindy` : "Mindy";
      if (allowRemoteImages) {
        if (!seen) {
          void api.setFlag([ref], "seen", false).catch(() => {});
        }
        return;
      }
      flagged = fetched.flagged;
      const wasUnread = !fetched.seen;
      const defer = wasUnread && mail.prefs.reading.mode !== "open";
      if (!defer) {
        seen = true;
        if (wasUnread) void notifyMailChanged(ref.accountId, ref.folder);
      } else {
        seen = false;
        void keepUnread();
      }
    } catch (e) {
      if (allowRemoteImages) {
        toasts.error(t("mail.reader.loadImagesFailed", { reason: userMessage(e) }));
      } else {
        error = userMessage(e);
      }
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    if (localEmlId) {
      const id = localEmlId;
      void loadLocalEml(id);
      return () => {
        alive = false;
        releaseLocalEml();
      };
    }
    if (!ref) {
      loading = false;
      error = t("reader.openErrorTitle");
      return () => {
        alive = false;
      };
    }
    const currentRef = ref;
    void contacts.ensureLoaded();
    const stopContacts = contacts.watchFocus();
    void (async () => {
      await mail.loadAccounts();
      void mail.loadFolders(currentRef.accountId);
      await loadMessage(false);
    })();
    return () => {
      alive = false;
      clearTimeout(readTimer);
      stopContacts();
    };
  });

  async function loadImages(always: boolean) {
    loadingImages = true;
    try {
      if (always && senderEmail) {
        await api.trustSender(senderEmail);
        await loadMessage(true);
        toasts.success(t("mail.reader.trusted", { email: senderEmail }));
      } else {
        await loadMessage(true);
      }
    } catch (e) {
      toasts.error(t("mail.reader.trustFailed", { reason: userMessage(e) }));
    } finally {
      loadingImages = false;
    }
  }

  function startComposeWindow(mode: "reply" | "replyAll" | "forward") {
    if (!ref) return;
    void api
      .openComposeWindow(ref.accountId, {
        mode,
        sourceFolder: ref.folder,
        sourceUid: ref.uid,
        sourceUidValidity: ref.uidValidity,
      })
      .catch((e) => toasts.error(userMessage(e)));
  }

  async function setSeen(value: boolean) {
    if (!ref || actionBusy) return;
    clearTimeout(readTimer);
    actionBusy = true;
    try {
      await api.setFlag([ref], "seen", value);
      const changed = seen !== value;
      seen = value;
      if (changed) await notifyMailChanged(ref.accountId, ref.folder);
    } catch (e) {
      toasts.error(t(value ? "mail.actions.markReadFailed" : "mail.actions.markUnreadFailed", { reason: userMessage(e) }));
    } finally {
      actionBusy = false;
    }
  }

  async function toggleFlag() {
    if (!ref || actionBusy) return;
    actionBusy = true;
    const next = !flagged;
    try {
      await api.setFlag([ref], "flagged", next);
      flagged = next;
      await notifyMailChanged(ref.accountId, ref.folder);
    } catch (e) {
      toasts.error(t(next ? "mail.actions.flagFailed" : "mail.actions.unflagFailed", { reason: userMessage(e) }));
    } finally {
      actionBusy = false;
    }
  }

  async function archiveMessage() {
    if (!ref || actionBusy) return;
    const folders = mail.accounts.folders[ref.accountId] ?? (await mail.loadFolders(ref.accountId));
    const archiveFolder = folders.find((f) => f.role === "archive");
    if (!archiveFolder) {
      specialRetry = "archive";
      mail.openSpecialFolders(ref.accountId, "archive");
      return;
    }
    await moveTo(ref.accountId, archiveFolder.path);
  }

  async function moveTo(targetAccountId: string, targetFolder: string) {
    if (!ref || actionBusy) return;
    if (targetAccountId === ref.accountId && targetFolder === ref.folder) return;
    actionBusy = true;
    try {
      if (targetAccountId === ref.accountId) {
        await api.moveMessages([ref], targetFolder);
        await notifyMailChanged(ref.accountId, ref.folder);
        await notifyMailChanged(targetAccountId, targetFolder);
        onclose();
        return;
      }
      const results = await api.moveAcrossAccounts([ref], targetAccountId, targetFolder);
      const tally = tallyResults(results, emptyTally());
      const result = results[0];
      if (result?.status === "moved") {
        await notifyMailChanged(ref.accountId, ref.folder);
        await notifyMailChanged(targetAccountId, targetFolder);
        onclose();
        return;
      }
      if (result?.status === "copiedOnly") {
        await notifyMailChanged(targetAccountId, targetFolder);
      }
      const targetAccount = mail.accounts.items.find((a) => a.id === targetAccountId);
      const targetFolderObj = (mail.accounts.folders[targetAccountId] ?? []).find((f) => f.path === targetFolder);
      const label = `${targetFolderObj ? folderLabel(targetFolderObj) : targetFolder} (${targetAccount?.email ?? targetAccountId})`;
      const summary = crossMoveSummaryText(tally, label);
      toasts[summary.kind](summary.text);
    } catch (e) {
      toasts.error(userMessage(e));
    } finally {
      actionBusy = false;
    }
  }

  async function deleteMessage(allowPermanent = false) {
    if (!ref || actionBusy) return;
    actionBusy = true;
    try {
      await api.deleteMessages([ref], allowPermanent);
      await notifyMailChanged(ref.accountId, ref.folder);
      onclose();
    } catch (e) {
      if (errorKind(e) === "confirm_permanent_delete") {
        confirmPermanent = true;
      } else if (errorKind(e) === "special_folder_missing") {
        specialRetry = "trash";
        mail.openSpecialFolders(ref.accountId, "trash");
      } else {
        toasts.error(userMessage(e));
      }
    } finally {
      actionBusy = false;
    }
  }

  async function reportSpam(isSpam: boolean) {
    if (!ref || actionBusy) return;
    actionBusy = true;
    try {
      await api.reportSpam([ref], isSpam);
      await notifyMailChanged(ref.accountId, ref.folder);
      onclose();
    } catch (e) {
      if (errorKind(e) === "special_folder_missing") {
        mail.openSpecialFolders(ref.accountId, "junk");
      } else {
        toasts.error(userMessage(e));
      }
    } finally {
      actionBusy = false;
    }
  }

  function openMenu(event: MouseEvent, label: string, items: MenuItem[]) {
    const r = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4, label, items };
  }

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

  const markItems = $derived.by((): MenuItem[] => [
    seen
      ? { label: t("common.markAsUnread"), icon: "mail", run: () => void setSeen(false) }
      : { label: t("messageList.menu.markRead"), icon: "check", run: () => void setSeen(true) },
    { label: flagged ? t("reader.unflag") : t("reader.flag"), icon: "star", run: () => void toggleFlag() },
  ]);

  /**
   * Every message action, in priority order. The bar holds the everyday ones; `menuOnly` ones always live in "···",
   * grouped and spelled out, so two actions never share an unlabelled icon. When narrow, the bar folds from the end too.
   * Fit uses the measured bar width (see the effect below), not a breakpoint.
   */
  const actions = $derived.by((): ToolbarAction[] => {
    const spamAction: ToolbarAction[] = spam.spam
      ? [{ id: "spam", label: t("reader.reportSpam"), icon: "junk", disabled: !detail || actionBusy, run: () => void reportSpam(true) }]
      : spam.notSpam
        ? [{ id: "spam", label: t("common.notSpam"), icon: "junk", disabled: !detail || actionBusy, run: () => void reportSpam(false) }]
        : [];
    return [
      { id: "reply", label: t("compose.title.reply"), title: t("reader.replyTitle"), labelled: true, icon: "reply", disabled: !detail, run: () => startComposeWindow("reply") },
      { id: "archive", label: t("common.archive"), labelled: true, icon: "archive", disabled: !detail || actionBusy, run: () => void archiveMessage() },
      { id: "delete", label: t("common.delete"), title: t("common.deleteShortcut"), labelled: true, icon: "trash", danger: true, disabled: !detail || actionBusy, run: () => void deleteMessage(false) },
      // The star stays on the bar only while the message is flagged: there it is a status, not one more button.
      { id: "mark", menuOnly: !flagged, label: t("reader.mark"), icon: "star", filled: flagged, active: flagged, disabled: !detail || actionBusy, open: (e) => openMenu(e, t("reader.mark"), markItems), submenu: markItems },
      { id: "replyAll", menuOnly: true, label: t("compose.title.replyAll"), title: t("reader.replyAllTitle"), icon: "replyAll", disabled: !detail, run: () => startComposeWindow("replyAll") },
      { id: "forward", menuOnly: true, label: t("compose.title.forward"), title: t("reader.forwardTitle"), icon: "forward", disabled: !detail, run: () => startComposeWindow("forward") },
      { id: "move", menuOnly: true, startsGroup: true, label: t("common.move"), menuLabel: t("reader.moveToFolder"), title: t("reader.moveToFolder"), icon: "move", disabled: !detail || actionBusy || !moveTargets.length, open: openMoveMenu, submenu: moveTargets },
      ...spamAction.map((a) => ({ ...a, menuOnly: true })),
      { id: "print", menuOnly: true, startsGroup: true, label: t("reader.printPdf"), icon: "printer", disabled: !detail || actionBusy, run: () => void messageAction("print") },
      { id: "export", menuOnly: true, label: t("reader.exportEml"), icon: "exportFile", disabled: !detail || actionBusy, run: () => void messageAction("export") },
      { id: "showOriginal", menuOnly: true, label: t("reader.showOriginal"), menuLabel: showOriginal ? t("reader.showFormatted") : t("reader.showOriginal"), icon: "code", disabled: !detail, pressed: showOriginal, run: () => (showOriginal = !showOriginal) },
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
    void showDarkMailToggle;
    void isLocalEml;
    const bar = toolbarEl;
    if (!bar) return;
    untrack(() => {
      const measured = measureToolbar(bar);
      budget = measured.budget;
      widths = { ...widths, ...measured.widths };
    });
  });

  async function openAtt(a: AttachmentInfo) {
    if (!detail) return;
    const progress = a.size >= OPEN_PROGRESS_BYTES ? toasts.show("info", t("mail.reader.attachmentPreparing"), 60000) : null;
    try {
      await api.openAttachment(refOf(detail), a.index);
    } catch (e) {
      toasts.error(t("mail.reader.attachmentOpenFailed", { reason: userMessage(e) }));
    } finally {
      if (progress !== null) toasts.dismiss(progress);
    }
  }

  async function saveAtt(a: AttachmentInfo) {
    if (!detail) return;
    saving = a.index;
    try {
      const path = await api.saveAttachment(refOf(detail), a.index);
      if (path) toasts.success(t("mail.reader.attachmentSaved", { path }));
    } catch (e) {
      toasts.error(t("mail.reader.attachmentSaveFailed", { reason: userMessage(e) }));
    } finally {
      saving = null;
    }
  }

  function showChipMenu(event: MouseEvent, a: AttachmentInfo) {
    event.preventDefault();
    chipMenu = {
      x: event.clientX,
      y: event.clientY,
      items: [
        { label: t("common.open"), icon: "paperclip", run: () => void openAtt(a) },
        { label: t("common.saveEllipsis"), icon: "download", run: () => void saveAtt(a) },
      ],
    };
  }

  async function messageAction(action: "print" | "export") {
    if (!detail || actionBusy) return;
    const msgRef = refOf(detail);
    actionBusy = true;
    try {
      if (action === "print") await printMessage(msgRef, api.getPrintMessage, printDocument);
      else {
        const path = await api.exportMessage(msgRef);
        if (path) toasts.success(t("mail.reader.attachmentSaved", { path }));
      }
    } catch (e) {
      toasts.error(t(action === "print" ? "reader.printFailed" : "reader.exportFailed", { reason: userMessage(e) }));
    } finally {
      actionBusy = false;
    }
  }

  function people(list: Address[]) {
    return contacts.resolveAddresses(list).map(formatAddress).join(", ");
  }
</script>

<section class="reader" aria-label={t("reader.section")}>
  <div class="toolbar" role="toolbar" aria-label={t("reader.toolbar")} data-tauri-drag-region bind:clientWidth={barWidth} bind:this={toolbarEl}>
    {#if isLocalEml}
      <span class="local-badge">{t("reader.localEmlBadge")}</span>
      {#if showDarkMailToggle}
        <button class={["tb", showOriginalColours && "active"]} type="button" title={t("reader.originalColours")} aria-label={t("reader.originalColours")} aria-pressed={showOriginalColours} onclick={() => (showOriginalColours = !showOriginalColours)}><Icon name="sun" size={17} /></button>
      {/if}
      <button class="tb" type="button" disabled={!detail} onclick={() => (showOriginal = !showOriginal)}><Icon name="mail" size={17} /><span class="lbl">{showOriginal ? t("reader.showFormatted") : t("reader.showOriginal")}</span></button>
    {:else}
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
    {/if}
    <span class="grow" data-grow data-tauri-drag-region></span>
  </div>

  <div class="scroll" use:scrollEdge>
    {#if error && !loading}
      <div class="error" role="alert">
        <Icon name="alert" size={22} />
        <p class="title">{t("reader.openErrorTitle")}</p>
        <p class="detail">{error}</p>
        <button class="btn" type="button" onclick={() => void (localEmlId ? loadLocalEml(localEmlId) : loadMessage(false))}>{t("reader.tryAgain")}</button>
      </div>
    {:else if detail || loading}
      <article>
        {#if detail}
          <h2 class="subject">{detail.subject || t("message.noSubject")}</h2>
          <div class="meta">
            <div class="from-row">
              <SenderAvatar email={headFrom?.email ?? ""} verified={false} label={initials(headFrom)} background="hsl({avatarHue(headFrom)} 45% 42%)" size={40} />
              <div class="who">
                <div class="from-line">
                  <span class="from-name">{addressLabel(headFrom) || t("common.unknownSender")}</span>
                  {#if headFrom?.name}<span class="from-email">&lt;{headFrom.email}&gt;</span>{/if}
                  <SenderBadge state={detail.senderState} {inJunk} mode="inline" />
                </div>
                <dl class={["recipients", showAllRecipients && "all"]}>
                  {#if detail.to.length}<dt>{t("reader.to")}</dt><dd>{people(detail.to)}</dd>{/if}
                  {#if detail.cc.length}<dt>Cc</dt><dd>{people(detail.cc)}</dd>{/if}
                  {#if detail.replyTo.length}<dt>{t("reader.replyTo")}</dt><dd>{people(detail.replyTo)}</dd>{/if}
                </dl>
                {#if detail.to.length + detail.cc.length > 2}
                  <button class="toggle" type="button" onclick={() => (showAllRecipients = !showAllRecipients)}>
                    {showAllRecipients ? t("common.showLess") : t("reader.showAllRecipients")}
                  </button>
                {/if}
              </div>
              <div class="when">
                {#if folderName}<span class="badge">{folderName}</span>{/if}
                <time class="date num" datetime={detail.date ?? undefined}>{formatFullDate(detail.date ?? null)}</time>
              </div>
            </div>
            <SenderBadge state={detail.senderState} {inJunk} mode="banner" />
          </div>
        {/if}

        {#if !detail}
          <div class="loading" aria-busy="true" aria-label={t("reader.loading")}>
            {#each [92, 85, 96, 70, 40] as w, i (i)}<span class="skeleton" style:width="{w}%"></span>{/each}
          </div>
        {:else}
          {#if detail.attachments.length}
            <ul class="attachments" aria-label={t("common.attachments")}>
              {#each detail.attachments as a (a.index)}
                {#if isLocalEml}
                  <li aria-label={a.filename}>
                    <Icon name="paperclip" size={14} />
                    <span class="att-name" title={displayAttachmentName(a.filename)}>{displayAttachmentName(a.filename) || t("reader.attachmentFallback")}</span>
                    <span class="att-size num">{formatSize(a.size)}</span>
                  </li>
                {:else}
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
                    <button class="icon-btn small" type="button" aria-label={t("reader.saveAttachment", { name: a.filename })} title={t("common.saveEllipsis")} disabled={saving === a.index} onclick={() => void saveAtt(a)}>
                      {#if saving === a.index}<span class="spinner"></span>{:else}<Icon name="download" size={14} />{/if}
                    </button>
                  </li>
                {/if}
              {/each}
            </ul>
          {/if}

          {#if chipMenu}
            <Menu x={chipMenu.x} y={chipMenu.y} items={chipMenu.items} label={t("reader.attachmentActions")} onclose={() => (chipMenu = null)} />
          {/if}

          {#if imagesBlocked}
            <div class="notice" role="status">
              <Icon name="imageOff" size={14} />
              {#if imagesOffered}
                <span class="notice-text">{t("reader.imagesBlocked")}</span>
                <button class="btn small" type="button" disabled={loadingImages} onclick={() => void loadImages(false)}>{t("common.showImages")}</button>
                {#if senderEmail}
                  <button class="btn small" type="button" disabled={loadingImages} onclick={() => void loadImages(true)}>{t("reader.alwaysShowFrom", { email: senderEmail })}</button>
                {/if}
              {:else}
                <span class="notice-text">{isLocalEml ? t("reader.imagesLocalBlocked") : t("reader.imagesJunkBlocked")}</span>
              {/if}
            </div>
          {/if}

          <TrackerNote count={detail.trackersBlocked} imagesShown={detail.remoteImages === "shown" && !junkImages} />

          {#if detail.calendarInvitation}
            <CalendarInvitationCard
              invitation={detail.calendarInvitation}
              accountId={isLocalEml ? undefined : detail.accountId}
              accountEmail={isLocalEml ? undefined : mail.accounts.items.find((a) => a.id === detail?.accountId)?.email}
              messageId={detail.messageId}
              source={isLocalEml ? null : refOf(detail)}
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
</section>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={menu.label} items={menu.live === "more" ? moreItems : menu.live === "move" ? moveTargets : menu.items} onclose={() => (menu = null)} />
{/if}

{#if mail.ui.specialDialog}
  {#key mail.ui.specialDialog}
    <SpecialFoldersDialog
      accountId={mail.ui.specialDialog.accountId}
      focus={mail.ui.specialDialog.focus}
      asking={mail.ui.specialDialog.asking}
      onclose={(saved) => {
        mail.closeSpecialFolders(saved);
        const retry = specialRetry;
        specialRetry = null;
        if (saved && retry === "archive") void archiveMessage();
        else if (saved && retry === "trash") void deleteMessage(false);
      }}
    />
  {/key}
{/if}

{#if confirmPermanent}
  <ConfirmDialog
    title={t("delete.confirm.title")}
    message={tp("delete.confirm.message", 1)}
    confirmLabel={t("delete.confirm.button", { count: 1 })}
    danger
    onconfirm={() => {
      confirmPermanent = false;
      void deleteMessage(true);
    }}
    oncancel={() => (confirmPermanent = false)}
  />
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
  .toolbar {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: var(--space-3) var(--space-3) var(--space-2) var(--space-4);
    min-height: 52px;
    border-bottom: 1px solid var(--border-subtle);
    container-type: inline-size;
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
  .tb[data-more] {
    color: var(--text-primary);
  }
  @container (max-width: 400px) {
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
  .local-badge {
    padding: 3px 10px;
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
    color: var(--text-secondary);
    font-size: var(--text-sm);
    margin-inline-end: var(--space-2);
    white-space: nowrap;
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
