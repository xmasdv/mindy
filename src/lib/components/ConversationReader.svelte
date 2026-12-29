<script lang="ts">
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import { addressLabel, folderLabel, formatAddress, formatFullDate, formatListDate, formatSize, senderLabel } from "#lib/format";
  import { mail } from "#lib/store.svelte";
  import { t, tp } from "#lib/i18n";
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { theme } from "#lib/theme.svelte";
  import { chipKeyOpens } from "#lib/attachment-open";
  import { displayAttachmentName } from "#lib/attachment-risk";
  import { avatarHue, initials } from "#lib/reader-avatar";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { refKey, refOf, sameRef, type Address, type AttachmentInfo, type ListRow, type MessageDetail, type MessageRef } from "#lib/types";
  import { actionScopeText } from "#lib/mail/conversations";
  import CalendarInvitationCard from "./CalendarInvitationCard.svelte";
  import Icon from "./Icon.svelte";
  import InlineComposer from "./InlineComposer.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import MessageFrame from "./MessageFrame.svelte";
  import SenderAvatar from "./SenderAvatar.svelte";
  import SenderBadge from "./SenderBadge.svelte";
  import TrackerNote from "./TrackerNote.svelte";

  interface Props {
    /** All members of the conversation, newest first. */
    members: MessageRef[];
    /** The opened (newest) anchor message ref. */
    anchorRef: MessageRef;
    /** Already-loaded detail for the anchor message (no duplicate fetch). */
    anchorDetail: MessageDetail | null;
    /** True while the anchor detail is still loading. */
    anchorLoading?: boolean;
    /** Optional list row for the anchor message. */
    summary?: ListRow;
    /** Display name of the current folder for the action-scope badge. */
    folderName: string;
    /** Whether every ancestor in the conversation was within the cached window. */
    complete?: boolean;
    /** Whether remote images can be offered for this folder. */
    imagesOffered?: boolean;
    /** Defensive guard: true when the anchor message is in Junk with remote images shown. */
    junkImages?: boolean;
    /** Show plain text instead of formatted HTML. */
    showOriginal?: boolean;
    /** Show original light colours when in dark theme. */
    showOriginalColours?: boolean;
    /** Slot for InlineComposer command bar. */
    cmdSlot?: HTMLElement | null;
    onloadImages?: (always: boolean) => Promise<void>;
    onopenAttachment?: (ref: MessageRef, attachment: AttachmentInfo) => Promise<void>;
    onsaveAttachment?: (ref: MessageRef, attachment: AttachmentInfo) => Promise<void>;
  }

  let {
    members,
    anchorRef,
    anchorDetail,
    anchorLoading = false,
    summary,
    folderName,
    complete,
    imagesOffered = true,
    junkImages = false,
    showOriginal = false,
    showOriginalColours = false,
    cmdSlot = null,
    onloadImages,
    onopenAttachment,
    onsaveAttachment,
  }: Props = $props();

  const anchorKey = $derived(refKey(anchorRef));
  const otherMembers = $derived(members.filter((m) => !sameRef(m, anchorRef)));
  const folderCount = $derived.by(() => {
    const inFolder = members.filter((m) => m.accountId === anchorRef.accountId && m.folder === anchorRef.folder).length;
    return inFolder || 1;
  });
  const isComplete = $derived(complete ?? (summary?.state === "live" && summary.conversation ? summary.conversation.complete : true));
  const threadSubject = $derived(anchorDetail?.subject || summary?.subject || t("message.noSubject"));
  const composing = $derived(!!anchorDetail && mail.composer.inlineOpen);
  const head = $derived(anchorDetail ?? (anchorLoading ? summary : undefined));
  const headFrom = $derived(head?.from[0] ? contacts.resolveAddress(head.from[0]) : undefined);
  const anchorInJunk = $derived(mail.folderRole(anchorRef.accountId, anchorRef.folder) === "junk");
  const anchorSenderState = $derived(anchorDetail?.senderState ?? summary?.senderState);
  const imagesBlocked = $derived(anchorDetail?.remoteImages === "blocked");
  const senderEmail = $derived(anchorDetail?.from[0]?.email ?? "");
  const mailUsesLightSheet = $derived(showOriginal || showOriginalColours || !theme.darkMessages);

  let headPhoto = $state<string | null>(null);
  let loadingImages = $state(false);
  let showAllRecipients = $state(false);
  let saving = $state<string | null>(null);
  let chipMenu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);

  const expanded = new SvelteSet<string>();
  const loading = new SvelteSet<string>();
  const errors = new SvelteMap<string, string>();
  let loadGeneration = 0;

  $effect(() => {
    const email = headFrom?.email ?? "";
    const verified = summary?.senderVerified ?? false;
    let live = true;
    headPhoto = null;
    if (email && verified) void contacts.photoForEmail(email).then((found) => { if (live) headPhoto = found; });
    return () => { live = false; };
  });

  $effect(() => {
    void anchorKey;
    loadGeneration++;
    expanded.clear();
    loading.clear();
    errors.clear();
    showAllRecipients = false;
    chipMenu = null;
  });

  async function loadImages(always: boolean) {
    if (!onloadImages) return;
    loadingImages = true;
    try {
      await onloadImages(always);
    } finally {
      loadingImages = false;
    }
  }

  async function openAtt(ref: MessageRef, a: AttachmentInfo) {
    if (onopenAttachment) await onopenAttachment(ref, a);
    else await mail.openAttachment(ref, a.index, a.size);
  }

  async function saveAtt(ref: MessageRef, a: AttachmentInfo) {
    const token = `${refKey(ref)}:${a.index}`;
    saving = token;
    try {
      if (onsaveAttachment) await onsaveAttachment(ref, a);
      else await mail.saveAttachment(ref, a.index);
    } finally {
      saving = null;
    }
  }

  function showChipMenu(event: MouseEvent, ref: MessageRef, a: AttachmentInfo) {
    event.preventDefault();
    chipMenu = {
      x: event.clientX,
      y: event.clientY,
      items: [
        { label: t("common.open"), icon: "paperclip", run: () => void openAtt(ref, a) },
        { label: t("common.saveEllipsis"), icon: "download", run: () => void saveAtt(ref, a) },
      ],
    };
  }

  function memberFolderName(member: MessageRef): string {
    const f = mail.accounts.folder(member.accountId, member.folder);
    return f ? folderLabel(f) : member.folder;
  }

  function memberSenderLabel(member: MessageRef): string {
    const key = refKey(member);
    const cached = mail.reader.detailCache.get(key);
    if (cached?.from.length) return senderLabel(contacts.resolveAddresses(cached.from)) || t("common.unknownSender");
    const listed = mail.list.find(key);
    if (listed?.from.length) return senderLabel(contacts.resolveAddresses(listed.from)) || t("common.unknownSender");
    return t("conversation.earlierMessage");
  }

  function memberDate(member: MessageRef): string | null {
    const key = refKey(member);
    return mail.reader.detailCache.get(key)?.date ?? mail.list.find(key)?.date ?? null;
  }

  function memberPreview(member: MessageRef): string {
    const key = refKey(member);
    const listed = mail.list.find(key);
    if (listed?.preview) return listed.preview;
    const cached = mail.reader.detailCache.get(key);
    if (!cached) return "";
    return cached.text.replace(/\s+/g, " ").trim().slice(0, 140);
  }

  function memberJunkImages(member: MessageRef, detail: MessageDetail): boolean {
    return mail.folderRole(member.accountId, member.folder) === "junk" && detail.remoteImages === "shown";
  }

  async function toggleMember(member: MessageRef) {
    const key = refKey(member);
    if (expanded.has(key)) {
      expanded.delete(key);
      return;
    }
    expanded.add(key);
    if (mail.reader.detailCache.has(key) || loading.has(key)) return;
    await fetchMember(member);
  }

  async function fetchMember(member: MessageRef) {
    const key = refKey(member);
    const gen = loadGeneration;
    loading.add(key);
    errors.delete(key);
    try {
      const detail = await api.getMessage(member, false);
      if (gen !== loadGeneration) return;
      mail.reader.cacheDetail(detail);
    } catch (e) {
      if (gen !== loadGeneration) return;
      errors.set(key, userMessage(e));
    } finally {
      if (gen === loadGeneration) loading.delete(key);
    }
  }
</script>

{#snippet people(list: Address[])}
  {#each list as entry, i (i)}{@const resolved = contacts.resolveAddress(entry)}{#if i}, {/if}<button class="person" type="button" onclick={(e) => contacts.openCard(entry, e.currentTarget as HTMLElement, e.detail === 0)}>{formatAddress(resolved)}</button>{/each}
{/snippet}

<article class="conversation">
  <header class="thread-head">
    <h2 class="subject">{threadSubject}</h2>
    <div class="thread-meta">
      <span class="pill num">{tp("conversation.count", members.length, { count: members.length })}</span>
      {#if folderName}
        <span class="scope">{actionScopeText(folderCount, folderName)}</span>
      {/if}
    </div>
    {#if !isComplete}
      <div class="incomplete" role="status">
        <Icon name="info" size={14} />
        <span>{t("conversation.incomplete")}</span>
      </div>
    {/if}
  </header>

  <section class="card anchor">
    {#if head && !composing}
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
              <SenderBadge state={anchorSenderState} inJunk={anchorInJunk} mode="inline" />
            </div>
            {#if anchorDetail}
              <dl class={["recipients", showAllRecipients && "all"]}>
                {#if anchorDetail.to.length}<dt>{t("reader.to")}</dt><dd>{@render people(anchorDetail.to)}</dd>{/if}
                {#if anchorDetail.cc.length}<dt>Cc</dt><dd>{@render people(anchorDetail.cc)}</dd>{/if}
                {#if anchorDetail.replyTo.length}<dt>{t("reader.replyTo")}</dt><dd>{@render people(anchorDetail.replyTo)}</dd>{/if}
              </dl>
              {#if anchorDetail.to.length + anchorDetail.cc.length > 2}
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
        <SenderBadge state={anchorSenderState} inJunk={anchorInJunk} mode="banner" />
      </div>
    {/if}

    {#if mail.composer.inlineOpen && mail.composer.draft}
      {#key mail.composer.draft}
        <InlineComposer draft={mail.composer.draft} cmdTarget={cmdSlot} />
      {/key}
    {/if}

    {#if !anchorDetail}
      <div class="loading" aria-busy="true" aria-label={t("reader.loading")}>
        {#each [92, 85, 96, 70, 40] as w, i (i)}<span class="skeleton" style:width="{w}%"></span>{/each}
      </div>
    {:else if !composing}
      {#if anchorDetail.attachments.length}
        {@const detailRef = refOf(anchorDetail)}
        <ul class="attachments" aria-label={t("common.attachments")}>
          {#each anchorDetail.attachments as a (a.index)}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -- the attachment chip is a focusable group so Enter/Space open it and Shift+F10 shows its menu -->
            <li
              role="group"
              aria-label={a.filename}
              tabindex="0"
              title={t("reader.attachmentHint")}
              ondblclick={() => void openAtt(detailRef, a)}
              onkeydown={(e) => { if (chipKeyOpens(e)) { e.preventDefault(); void openAtt(detailRef, a); } }}
              oncontextmenu={(e) => showChipMenu(e, detailRef, a)}
            >
              <Icon name="paperclip" size={14} />
              <span class="att-name" title={displayAttachmentName(a.filename)}>{displayAttachmentName(a.filename) || t("reader.attachmentFallback")}</span>
              <span class="att-size num">{formatSize(a.size)}</span>
              <button class="icon-btn small" type="button" aria-label={t("reader.openAttachment", { name: a.filename })} title={t("common.open")} onclick={() => void openAtt(detailRef, a)}>
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" /></svg>
              </button>
              <button class="icon-btn small" type="button" aria-label={t("reader.saveAttachment", { name: a.filename })} title={t("common.saveEllipsis")} disabled={saving === `${refKey(detailRef)}:${a.index}`} onclick={() => void saveAtt(detailRef, a)}>
                {#if saving === `${refKey(detailRef)}:${a.index}`}<span class="spinner"></span>{:else}<Icon name="download" size={14} />{/if}
              </button>
            </li>
          {/each}
        </ul>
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

      <TrackerNote count={anchorDetail.trackersBlocked} imagesShown={anchorDetail.remoteImages === "shown" && !junkImages} />

      {#if anchorDetail.calendarInvitation}
        <CalendarInvitationCard
          invitation={anchorDetail.calendarInvitation}
          accountId={anchorDetail.accountId}
          accountEmail={mail.accounts.items.find((a) => a.id === anchorDetail.accountId)?.email}
          messageId={anchorDetail.messageId}
          source={refOf(anchorDetail)}
        />
      {/if}

      <div class={["body", mailUsesLightSheet && "light-sheet"]}>
        {#if anchorDetail.html.trim() && !showOriginal && !junkImages}
          <MessageFrame html={anchorDetail.html} title={t("reader.bodyTitle", { subject: anchorDetail.subject })} originalColours={showOriginalColours} />
        {:else}
          <pre class="plain">{anchorDetail.text}</pre>
        {/if}
      </div>
    {/if}
  </section>

  {#if otherMembers.length}
    <div class="older-list">
      {#each otherMembers as member (refKey(member))}
        {@const key = refKey(member)}
        {@const isOpen = expanded.has(key)}
        {@const isLoading = loading.has(key)}
        {@const error = errors.get(key)}
        {@const detail = mail.reader.detailCache.get(key)}
        {@const differentFolder = member.folder !== anchorRef.folder}
        {@const date = memberDate(member)}
        {@const preview = memberPreview(member)}
        <section class={["card member", isOpen && "expanded"]}>
          <button
            class="member-toggle"
            type="button"
            aria-expanded={isOpen}
            aria-label={isOpen ? t("conversation.collapseMessage") : t("conversation.expandMessage")}
            onclick={() => void toggleMember(member)}
          >
            <span class="chev" aria-hidden="true">
              <Icon name={isOpen ? "chevronDown" : "chevronRight"} size={14} />
            </span>
            <span class="member-head">
              <span class="member-line">
                <span class="member-sender">{memberSenderLabel(member)}</span>
                {#if differentFolder}
                  <span class="badge">{memberFolderName(member)}</span>
                {/if}
                {#if date}
                  <time class="date num" datetime={date} title={formatFullDate(date)}>{formatListDate(date)}</time>
                {/if}
              </span>
              {#if !isOpen && preview}
                <span class="member-preview">{preview}</span>
              {/if}
            </span>
          </button>

          {#if isOpen}
            <div class="member-body">
              {#if isLoading && !detail}
                <div class="loading" aria-busy="true" aria-label={t("reader.loading")}>
                  {#each [88, 94, 66] as w, i (i)}<span class="skeleton" style:width="{w}%"></span>{/each}
                </div>
              {:else if error && !detail}
                <div class="member-error" role="alert">
                  <span>{t("conversation.loadError", { reason: error })}</span>
                  <button class="btn small" type="button" onclick={() => void fetchMember(member)}>{t("reader.tryAgain")}</button>
                </div>
              {:else if detail}
                {@const mFrom = detail.from[0] ? contacts.resolveAddress(detail.from[0]) : undefined}
                {@const mRef = refOf(detail)}
                {@const mInJunk = mail.folderRole(member.accountId, member.folder) === "junk"}
                <div class="member-meta">
                  <div class="from-line">
                    {#if mFrom}
                      <button class="from-name" type="button" onclick={(e) => contacts.openCard(mFrom, e.currentTarget as HTMLElement, e.detail === 0)}>{addressLabel(mFrom) || t("common.unknownSender")}</button>
                      {#if mFrom.name}<span class="from-email">&lt;{mFrom.email}&gt;</span>{/if}
                    {:else}
                      <span class="from-name">{t("common.unknownSender")}</span>
                    {/if}
                    <SenderBadge state={detail.senderState} inJunk={mInJunk} mode="inline" />
                    {#if detail.date}
                      <time class="date num" datetime={detail.date}>{formatFullDate(detail.date)}</time>
                    {/if}
                  </div>
                  <SenderBadge state={detail.senderState} inJunk={mInJunk} mode="banner" />
                  {#if detail.to.length || detail.cc.length}
                    <dl class="recipients all">
                      {#if detail.to.length}<dt>{t("reader.to")}</dt><dd>{@render people(detail.to)}</dd>{/if}
                      {#if detail.cc.length}<dt>Cc</dt><dd>{@render people(detail.cc)}</dd>{/if}
                    </dl>
                  {/if}
                </div>

                {#if detail.attachments.length}
                  <ul class="attachments" aria-label={t("common.attachments")}>
                    {#each detail.attachments as a (a.index)}
                      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -- the attachment chip is a focusable group so Enter/Space open it and Shift+F10 shows its menu -->
                      <li
                        role="group"
                        aria-label={a.filename}
                        tabindex="0"
                        title={t("reader.attachmentHint")}
                        ondblclick={() => void openAtt(mRef, a)}
                        onkeydown={(e) => { if (chipKeyOpens(e)) { e.preventDefault(); void openAtt(mRef, a); } }}
                        oncontextmenu={(e) => showChipMenu(e, mRef, a)}
                      >
                        <Icon name="paperclip" size={14} />
                        <span class="att-name" title={displayAttachmentName(a.filename)}>{displayAttachmentName(a.filename) || t("reader.attachmentFallback")}</span>
                        <span class="att-size num">{formatSize(a.size)}</span>
                        <button class="icon-btn small" type="button" aria-label={t("reader.openAttachment", { name: a.filename })} title={t("common.open")} onclick={() => void openAtt(mRef, a)}>
                          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" /></svg>
                        </button>
                        <button class="icon-btn small" type="button" aria-label={t("reader.saveAttachment", { name: a.filename })} title={t("common.saveEllipsis")} disabled={saving === `${refKey(mRef)}:${a.index}`} onclick={() => void saveAtt(mRef, a)}>
                          {#if saving === `${refKey(mRef)}:${a.index}`}<span class="spinner"></span>{:else}<Icon name="download" size={14} />{/if}
                        </button>
                      </li>
                    {/each}
                  </ul>
                {/if}

                <TrackerNote count={detail.trackersBlocked} imagesShown={detail.remoteImages === "shown" && !memberJunkImages(member, detail)} />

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
                  {#if detail.html.trim() && !showOriginal && !memberJunkImages(member, detail)}
                    <MessageFrame html={detail.html} title={t("reader.bodyTitle", { subject: detail.subject })} originalColours={showOriginalColours} />
                  {:else}
                    <pre class="plain">{detail.text}</pre>
                  {/if}
                </div>
              {/if}
            </div>
          {/if}
        </section>
      {/each}
    </div>
  {/if}
</article>

{#if chipMenu}
  <Menu x={chipMenu.x} y={chipMenu.y} items={chipMenu.items} label={t("reader.attachmentActions")} onclose={() => (chipMenu = null)} />
{/if}

<style>
  .conversation {
    padding: var(--space-5) 28px var(--space-8);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .thread-head {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .subject {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-xl);
    font-weight: 600;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .thread-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .pill {
    display: inline-flex;
    align-items: center;
    padding: 1px 8px;
    border-radius: var(--radius-pill);
    background: var(--surface-sunken);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 600;
  }
  .scope {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
  .incomplete {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
  .card {
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-card);
    background: var(--surface-base);
  }
  .card.anchor {
    padding: var(--space-4);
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
  .from-name:hover,
  .person:hover {
    text-decoration: underline;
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
    font-size: var(--text-xs);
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
  .recipients-slot {
    height: 20px;
    height: 1lh;
    margin-top: 6px;
    font-size: var(--text-sm);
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
  :global(:root[data-theme="dark"]) .body.light-sheet {
    background: var(--mail-sheet-bg);
    padding: var(--space-3) var(--space-4);
  }
  .plain {
    margin: 0;
    font-family: var(--font-ui);
    font-size: var(--text-body);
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
    margin-top: var(--space-3);
  }
  .loading .skeleton {
    display: block;
    height: 11px;
  }
  .older-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .member-toggle {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    width: 100%;
    padding: var(--space-3) var(--space-4);
    border: 0;
    border-radius: var(--radius-card);
    background: transparent;
    color: inherit;
    text-align: start;
    cursor: pointer;
  }
  .member-toggle:hover {
    background: var(--selection-hover);
  }
  .member-toggle:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: -2px;
  }
  .chev {
    flex: none;
    display: grid;
    margin-top: 2px;
    color: var(--text-secondary);
  }
  .member-head {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .member-line {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  .member-sender {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    font-size: var(--text-body);
    color: var(--text-primary);
  }
  .member-preview {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .member-body {
    padding: 0 var(--space-4) var(--space-4);
    border-top: 1px solid var(--border-subtle);
  }
  .member-meta {
    padding-top: var(--space-3);
    padding-bottom: var(--space-2);
    border-bottom: 1px solid var(--border-subtle);
  }
  .member-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding-top: var(--space-3);
    color: var(--status-danger);
    font-size: var(--text-sm);
  }
</style>
