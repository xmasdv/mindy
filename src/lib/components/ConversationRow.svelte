<script lang="ts">
  import { addressListLabel, senderLabel, formatFullDate, formatListDate } from "#lib/format";
  import { t, tp } from "#lib/i18n";
  import { accountColor, avatarColor, initials } from "#lib/avatar";
  import { rowRef } from "#lib/mail/rows";
  import type { ListRow } from "#lib/types";
  import { showListAuthenticityMarker } from "#lib/sender-state";
  import Icon from "./Icon.svelte";
  import { domId } from "./MessageRow.svelte";
  import SenderAvatar from "./SenderAvatar.svelte";
  import { contacts } from "#lib/stores/contacts.svelte";

  interface Props {
    message: ListRow;
    /** 1-based position among the message rows of the list (the grid's aria-rowindex). */
    rowIndex: number;
    compact: boolean;
    /** Several rows are selected: the selection toolbar acts, so the row shows no buttons of its own. */
    batch?: boolean;
    /** Sent and Drafts show the recipients instead of the sender. */
    showRecipients: boolean;
    selected: boolean;
    cursor: boolean;
    open: boolean;
    /** The account chip; set only in unified views. */
    account: { id: string; label: string; email: string } | null;
    /** Resolved role of the row's folder (the unverified marker only shows in Inbox). */
    folderRole?: string | null;
    /** Whether the privacy setting for the Inbox unverified-sender marker is enabled. */
    showUnverifiedMarker?: boolean;
    /** A primary-button press that starts a pointer gesture (not on a button or input). */
    onpress: (event: PointerEvent) => void;
    /** A click that is not on an action button. */
    onchoose: (event: MouseEvent) => void;
    /** A double-click that is not on an action button. */
    onopenwindow?: (event: MouseEvent) => void;
    oncontext: (event: MouseEvent) => void;
    ontoggleflag: () => void;
    ondelete: () => void;
    /** Absent where archiving makes no sense (Archive, Drafts). */
    onarchive?: () => void;
  }
  let { message: m, rowIndex, compact, batch = false, showRecipients, selected: chosen, cursor, open, account, folderRole = null, showUnverifiedMarker = false, onpress, onchoose, onopenwindow, oncontext, ontoggleflag, ondelete, onarchive }: Props = $props();

  const canDelete = $derived(rowRef(m) !== null);
  const unverifiedMarker = $derived(showListAuthenticityMarker(m.senderState, folderRole, showUnverifiedMarker));

  const meta = $derived(m.state === "live" ? m.conversation : undefined);
  const count = $derived(meta?.count ?? 1);
  const complete = $derived(meta?.complete ?? true);

  const person = $derived.by(() => {
    const raw = showRecipients ? m.to[0] : m.from[0];
    return raw ? contacts.resolveAddress(raw) : undefined;
  });

  function sender() {
    if (showRecipients) return m.to.length ? t("messageList.row.toRecipients", { addresses: addressListLabel(contacts.resolveAddresses(m.to)) }) : t("messageList.row.noRecipients");
    return senderLabel(contacts.resolveAddresses(m.from)) || t("messageList.row.noSender");
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions, a11y_interactive_supports_focus -- keyboard is handled by the grid (aria-activedescendant); the row only adds pointer gestures -->
<div
  id={domId(m.id)}
  role="row"
  aria-rowindex={rowIndex}
  aria-selected={chosen}
  class={["row", compact && "compact", batch && "batch", !compact && !m.preview && "no-preview", !m.seen && "unread", cursor && "cursor", open && "open"]}
  onpointerdown={(event) => {
    if (event.button !== 0 || !event.isPrimary || (event.target as Element).closest("button, input")) return;
    onpress(event);
  }}
  ondragstart={(event) => event.preventDefault()}
  oncontextmenu={(event) => {
    event.preventDefault();
    oncontext(event);
  }}
  onclick={(event) => {
    // Action buttons sit in their own cell of this row: their clicks are theirs, not the row's.
    if ((event.target as Element).closest("button")) return;
    onchoose(event);
  }}
  ondblclick={(event) => {
    if ((event.target as Element).closest("button")) return;
    onopenwindow?.(event);
  }}
>
  <div role="gridcell" class="cell main">
    <span class="dot" aria-hidden="true"></span>
    {#if !compact}
      <SenderAvatar email={showRecipients ? "" : (person?.email ?? "")} verified={m.senderVerified} label={initials(person)} background={avatarColor(person?.email ?? "")} />
    {/if}
    <div class="content">
      <div class="line1">
        {#if !showRecipients && person}
          <!-- The sender's name opens their card; the press does not select the row. -->
          <span class="from"><button class="from-btn" type="button" onpointerdown={(e) => e.stopPropagation()} onclick={(e) => { e.stopPropagation(); contacts.openCard(person, e.currentTarget as HTMLElement, e.detail === 0); }}>{sender()}</button></span>
        {:else}
          <span class="from">{sender()}</span>
        {/if}
        {#if unverifiedMarker}<span class="auth-marker" title={t("auth.markerLabel")} role="img" aria-label={t("auth.markerLabel")}></span>{/if}
        {#if count > 1}
          <span class="conv-count num" aria-label={tp("conversation.count", count, { count })}>{count}</span>
        {/if}
        {#if !complete}
          <span class="conv-incomplete" title={t("conversation.incomplete")}><Icon name="info" size={12} label={t("conversation.incomplete")} /></span>
        {/if}
        {#if m.answered}<span class="answered" title={t("messageList.row.replied")}><Icon name="reply" size={12} label={t("messageList.row.replied")} /></span>{/if}
        {#if account}<span class="acct" title={account.email} style:--chip={accountColor(account.id)}><span class="acct-text" aria-hidden="true">{account.label}</span><span class="sr-only">{account.email}</span></span>{/if}
        {#if m.flagged}<span class="flag" aria-hidden="true"><Icon name="star" size={13} filled /></span>{/if}
    <time class="date num" datetime={m.date ?? undefined} title={formatFullDate(m.date)}>{formatListDate(m.date)}</time>
      </div>
      <div class="line2">
        <span class="subject">{m.subject || t("message.noSubject")}</span>
      </div>
      {#if !compact && m.preview}<div class="preview">{m.preview}</div>{/if}
    </div>
    {#if !m.seen}<span class="sr-only">{t("conversation.unread")}</span>{/if}
  </div>
  <!-- Action buttons sit in their own cell: buttons never sit inside the cell that selects the row. -->
  <div role="gridcell" class="cell actions">
    <button
      type="button"
      tabindex="-1"
      class={["star", m.flagged && "on"]}
      aria-label={m.flagged ? t("messageList.row.unflag") : t("messageList.row.flag")}
      aria-pressed={m.flagged}
      onclick={ontoggleflag}
    >
      <Icon name="star" size={16} filled={m.flagged} />
    </button>
    {#if canDelete && onarchive}
      <button
        type="button"
        tabindex="-1"
        class="archive-btn"
        aria-label={t("common.archive")}
        title={t("common.archive")}
        onclick={onarchive}
      >
        <Icon name="archive" size={16} />
      </button>
    {/if}
    {#if canDelete}
      <button
        type="button"
        tabindex="-1"
        class="delete-btn"
        aria-label={t("conversation.row.delete")}
        title={t("conversation.row.delete")}
        onclick={ondelete}
      >
        <Icon name="trash" size={16} />
      </button>
    {/if}
  </div>
</div>

<style>
  .content {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .preview {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    margin-top: 2px;
    font-size: var(--text-sm);
    font-weight: 400;
    line-height: 1.38;
    color: var(--row-muted, var(--text-placeholder));
  }
  .row.compact {
    padding-block: 5px;
    align-items: center;
  }
  .flag {
    flex: none;
    display: grid;
    color: var(--row-flag, var(--data-flagged));
  }
  .row.compact .content {
    flex-direction: row;
    align-items: center;
    gap: var(--space-2);
  }
  .row.compact .line1,
  .row.compact .line2 {
    display: contents;
  }
  .row.compact .from {
    flex: 0 0 32%;
  }
  .row.compact .flag {
    order: 4;
  }
  .row.compact .date {
    order: 5;
  }
  :global(.list.kbd:focus-visible) .row.cursor {
    box-shadow: inset 0 0 0 2px var(--border-focus);
  }
  .row {
    position: relative;
    display: flex;
    flex-direction: row;
    align-items: flex-start;
    gap: 10px;
    margin: 0 var(--space-2);
    padding: 8px 10px 8px 22px;
    font-size: var(--text-body);
    border-radius: var(--radius-row);
    border-bottom: var(--row-separator);
    cursor: default;
    user-select: none;
    -webkit-user-select: none;
    -webkit-user-drag: none;
    touch-action: none;
    transition: background-color var(--dur-fast) var(--ease);
  }
  .row :global(*) {
    -webkit-user-drag: none;
    user-select: none;
  }
  .row:hover {
    background: var(--selection-hover);
    border-bottom-color: transparent;
  }
  .row.cursor {
    background: var(--selection-hover);
    box-shadow: inset 0 0 0 1px var(--border-default);
  }
  .row.open {
    background: var(--selection-strong-bg);
    box-shadow: none;
    border-bottom-color: transparent;
    --row-text: var(--selection-strong-text);
    --row-muted: var(--selection-strong-muted);
    --row-dot: var(--selection-strong-dot);
    --row-flag: var(--selection-strong-flag);
    --row-danger: var(--selection-strong-danger);
    --row-danger-bg: var(--selection-strong-danger-bg);
  }
  .row.open:hover {
    background: var(--selection-strong-bg-hover);
  }
  .row.open::before {
    content: "";
    position: absolute;
    inset-inline-start: 0;
    top: 8px;
    bottom: 8px;
    width: 2px;
    border-radius: 2px;
    background: var(--selection-strong-edge);
  }
  .dot {
    position: absolute;
    inset-inline-start: 7px;
    top: 21px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: transparent;
  }
  .row.compact .dot {
    top: 50%;
    transform: translateY(-50%);
  }
  .unread .dot {
    background: var(--row-dot, var(--data-unread));
  }
  .line1,
  .line2 {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  .from {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-body);
    font-weight: 600;
    letter-spacing: -0.005em;
    color: var(--row-text, var(--text-primary));
  }
  .from-btn {
    /* As wide as the name, not the column: a click on the empty space beside it opens the message. */
    display: block;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: inherit;
    font-weight: 400;
    letter-spacing: inherit;
    color: inherit;
    padding: 0;
    border: 0;
    background: none;
    text-align: start;
    cursor: pointer;
  }
  .unread .from-btn {
    font-weight: 700;
  }
  .from-btn:focus-visible {
    outline-offset: -2px;
  }
  .from-btn:hover {
    text-decoration: underline;
  }
  .conv-count {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 18px;
    height: 18px;
    padding: 0 6px;
    border-radius: var(--radius-pill);
    background: var(--surface-sunken);
    color: var(--row-muted, var(--text-secondary));
    font-size: var(--text-xs);
    font-weight: 600;
    line-height: 18px;
  }
  .unread .conv-count {
    background: var(--nav-badge);
    color: var(--row-text, var(--text-primary));
  }
  .conv-incomplete {
    flex: none;
    display: grid;
    color: var(--row-muted, var(--text-secondary));
  }
  .answered {
    color: var(--row-muted, var(--text-secondary));
    display: grid;
  }
  .auth-marker {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--status-warning);
  }
  .date {
    flex: none;
    font-size: var(--text-sm);
    color: var(--row-muted, var(--text-secondary));
  }
  .subject {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-md);
    font-weight: 500;
    color: var(--row-muted, var(--text-secondary));
  }
  .unread .from {
    font-weight: 700;
    color: var(--row-text, var(--text-primary));
  }
  .unread .subject {
    font-weight: 600;
    color: var(--row-text, var(--text-primary));
  }
  .acct {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 140px;
    display: inline-flex;
    align-items: center;
    padding: 0 6px;
    height: 18px;
    border-radius: var(--radius-sm);
    font-size: var(--text-xs);
    font-weight: 600;
    line-height: 18px;
    background: var(--chip);
    color: var(--avatar-text);
    border: 0;
  }
  .acct-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row.open .acct {
    box-shadow: var(--selection-strong-chip-ring);
  }
  .cell.main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: row;
    align-items: inherit;
    gap: 10px;
  }
  /* Action buttons sit side-by-side below the date on the right (or inline on compact rows). */
  .cell.actions {
    position: absolute;
    inset-inline-end: 8px;
    top: 30px;
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    background: transparent;
    opacity: 0;
    pointer-events: none;
    transition:
      opacity var(--dur-fast) var(--ease),
      background-color var(--dur-fast) var(--ease),
      border-color var(--dur-fast) var(--ease),
      box-shadow var(--dur-fast) var(--ease);
  }
  /* The row's own buttons show only under the pointer (or on the open row of a touch screen): at rest the text keeps the space. */
  .row:hover .cell.actions,
  .row:focus-within .cell.actions {
    background: var(--surface-raised);
    border-color: var(--border-subtle);
    box-shadow: var(--btn-shadow);
    opacity: 1;
    pointer-events: auto;
  }
  @media (hover: none) {
    .row.open .cell.actions {
      background: var(--surface-raised);
      border-color: var(--border-subtle);
      opacity: 1;
      pointer-events: auto;
    }
  }
  .row.batch .cell.actions {
    display: none;
  }
  .row:not(.compact):not(.no-preview) {
    min-height: 90px;
  }
  .row.no-preview {
    min-height: 66px;
  }
  .row.compact .cell.actions {
    top: 50%;
    transform: translateY(-50%);
  }
  /* Rows with a preview are tall enough to stack the buttons in a narrow column: more text stays readable. */
  .row:not(.compact):not(.no-preview) .cell.actions {
    top: 50%;
    transform: translateY(-50%);
    flex-direction: column;
    gap: 0;
  }
  /* The time steps aside instead of going under the column. */
  .row:not(.compact, .no-preview, .batch):is(:hover, :focus-within) .line1 {
    padding-inline-end: 36px;
  }
  /* The text fades out before the buttons while they show. */
  .row {
    --actions-width: 90px;
  }
  .row:not(.compact):not(.no-preview) {
    --actions-width: 34px;
  }
  .row:not(.batch):is(:hover, :focus-within) :is(.line2, .preview) {
    mask-image: linear-gradient(to right, #000 calc(100% - var(--actions-width) - 18px), transparent calc(100% - var(--actions-width)));
  }
  .row:not(.batch):is(:hover, :focus-within) :is(.line2, .preview):dir(rtl) {
    mask-image: linear-gradient(to left, #000 calc(100% - var(--actions-width) - 18px), transparent calc(100% - var(--actions-width)));
  }
  .row.compact:not(.batch):is(:hover, :focus-within) :is(.date, .flag) {
    visibility: hidden;
  }
  .star,
  .archive-btn,
  .delete-btn {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    margin: 0;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    transition:
      color var(--dur-fast) var(--ease),
      background-color var(--dur-fast) var(--ease),
      border-color var(--dur-fast) var(--ease);
  }
  .archive-btn:hover {
    color: var(--text-primary);
    background: var(--action-quiet-hover);
  }
  .star:hover {
    color: var(--data-flagged);
    background: var(--action-quiet-hover);
  }
  .star.on {
    color: var(--data-flagged);
  }
  .delete-btn:hover {
    color: var(--status-danger);
    background: var(--status-danger-bg);
  }
</style>
