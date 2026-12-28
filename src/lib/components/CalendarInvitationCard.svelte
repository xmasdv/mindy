<script lang="ts">
  import { api, openExternal } from "#lib/api";
  import {
    canRespondToInvitation,
    formatCalendarPerson,
    formatInvitationWhen,
    isSafeMeetingUrl,
    rememberRsvp,
    resolveUserRsvpStatus,
  } from "#lib/calendar-invitation";
  import { userMessage } from "#lib/errors";
  import { t } from "#lib/i18n";
  import { createLinkGate } from "#lib/link-safety";
  import { toasts } from "#lib/toast.svelte";
  import type { CalendarInvitation, CalendarRsvpStatus, ImipResponse, MessageRef } from "#lib/types";
  import Icon from "./Icon.svelte";
  import LinkWarningDialog from "./LinkWarningDialog.svelte";

  interface Props {
    invitation: CalendarInvitation;
    accountId?: string;
    accountEmail?: string;
    messageId?: string | null;
    source?: MessageRef | null;
  }

  let { invitation, accountId, accountEmail, messageId = null, source = null }: Props = $props();

  let sending = $state<ImipResponse | null>(null);
  let localStatus = $state<CalendarRsvpStatus | null>(null);
  let showAllAttendees = $state(false);
  let pendingLink = $state<{ href: string; shownHost: string; realHost: string } | null>(null);

  const MAX_VISIBLE_ATTENDEES = 6;

  // Reset per-card transient state when switching to a different invitation.
  $effect(() => {
    void invitation.uid;
    void invitation.sequence;
    sending = null;
    localStatus = null;
    showAllAttendees = false;
  });

  const currentStatus = $derived<CalendarRsvpStatus | null>(
    localStatus ?? resolveUserRsvpStatus(invitation, accountId, accountEmail),
  );
  const isCancelled = $derived(invitation.method === "cancel");
  const isUpdated = $derived(invitation.method === "request" && invitation.sequence > 0);
  const isReply = $derived(invitation.method === "reply");
  const hasResponded = $derived(
    currentStatus === "accepted" || currentStatus === "tentative" || currentStatus === "declined",
  );
  const showRsvpButtons = $derived(canRespondToInvitation(invitation, accountId));
  const safeMeetingUrl = $derived(isSafeMeetingUrl(invitation.meetingUrl) ? invitation.meetingUrl : null);
  const whenText = $derived(formatInvitationWhen(invitation));
  const visibleAttendees = $derived(
    showAllAttendees ? invitation.attendees : invitation.attendees.slice(0, MAX_VISIBLE_ATTENDEES),
  );
  const hiddenAttendeeCount = $derived(Math.max(0, invitation.attendees.length - MAX_VISIBLE_ATTENDEES));

  function openLink(href: string) {
    openExternal(href)
      .then((opened) => {
        if (!opened) toasts.info(t("reader.linkUnsupported"));
      })
      .catch(() => toasts.error(t("reader.linkOpenFailed")));
  }

  const linkGate = createLinkGate(openLink);

  function handleMeetingClick(e: MouseEvent) {
    if (!safeMeetingUrl) return;
    e.preventDefault();
    linkGate.handle(safeMeetingUrl, safeMeetingUrl);
    pendingLink = linkGate.pending;
  }

  function statusLabel(status: CalendarRsvpStatus): string {
    switch (status) {
      case "accepted":
        return t("calendar.status.accepted");
      case "tentative":
        return t("calendar.status.tentative");
      case "declined":
        return t("calendar.status.declined");
      case "needsAction":
        return t("calendar.status.needsAction");
    }
  }

  async function respond(response: ImipResponse) {
    if (!accountId || !invitation.organizer?.email || sending || hasResponded) return;
    sending = response;
    try {
      await api.sendImipReply({
        accountId,
        uid: invitation.uid,
        sequence: invitation.sequence,
        summary: invitation.summary,
        start: invitation.start,
        end: invitation.end,
        allDay: invitation.allDay,
        organizerEmail: invitation.organizer.email,
        organizerName: invitation.organizer.name ?? undefined,
        response,
        inReplyTo: messageId ?? undefined,
        source: source ?? null,
      });
      rememberRsvp(accountId, invitation.uid, invitation.sequence, response);
      localStatus = response;
      toasts.info(
        response === "accepted"
          ? t("calendar.toast.accepted")
          : response === "tentative"
            ? t("calendar.toast.tentative")
            : t("calendar.toast.declined"),
      );
    } catch (err) {
      toasts.error(t("calendar.toast.failed", { reason: userMessage(err) }));
    } finally {
      sending = null;
    }
  }
</script>

<section class={["invite-card", isCancelled && "cancelled"]} aria-label={t("calendar.regionLabel")}>
  <div class="invite-head">
    <div class="invite-title-row">
      <span class="invite-icon" aria-hidden="true"><Icon name="calendar" size={18} /></span>
      <h3 class="invite-title">{invitation.summary || t("calendar.untitled")}</h3>
    </div>
    <div class="invite-badges">
      {#if isCancelled}
        <span class="pill danger">{t("calendar.badge.cancelled")}</span>
      {:else if isUpdated}
        <span class="pill info">{t("calendar.badge.updated")}</span>
      {:else if isReply}
        <span class="pill info">{t("calendar.badge.reply")}</span>
      {/if}
      {#if !isCancelled && hasResponded && currentStatus}
        <span
          class={[
            "pill",
            currentStatus === "accepted" && "success",
            currentStatus === "tentative" && "warning",
            currentStatus === "declined" && "danger",
          ]}
          data-rsvp-status={currentStatus}
        >
          {statusLabel(currentStatus)}
        </span>
      {/if}
    </div>
  </div>

  <dl class="invite-meta">
    <dt><Icon name="clock" size={14} /><span>{t("calendar.when")}</span></dt>
    <dd>{whenText}</dd>

    {#if invitation.organizer}
      <dt><Icon name="user" size={14} /><span>{t("calendar.organizer")}</span></dt>
      <dd>{formatCalendarPerson(invitation.organizer)}</dd>
    {/if}

    {#if invitation.location}
      <dt><Icon name="pin" size={14} /><span>{t("calendar.location")}</span></dt>
      <dd>{invitation.location}</dd>
    {/if}

    {#if invitation.attendees.length > 0}
      <dt><Icon name="users" size={14} /><span>{t("calendar.attendees")}</span></dt>
      <dd>
        <ul class="attendees">
          {#each visibleAttendees as attendee (attendee.email)}
            <li>
              <span>{attendee.name || attendee.email}</span>
              {#if attendee.status && attendee.status !== "needsAction"}
                <span class={["att-status", attendee.status]}>{statusLabel(attendee.status)}</span>
              {/if}
            </li>
          {/each}
        </ul>
        {#if hiddenAttendeeCount > 0}
          <button
            class="toggle-attendees"
            type="button"
            onclick={() => (showAllAttendees = !showAllAttendees)}
          >
            {showAllAttendees ? t("common.showLess") : t("calendar.moreAttendees", { count: hiddenAttendeeCount })}
          </button>
        {/if}
      </dd>
    {/if}
  </dl>

  {#if safeMeetingUrl || showRsvpButtons}
    <div class="invite-actions">
      {#if showRsvpButtons}
        <div class="rsvp-group" role="group" aria-label={t("calendar.regionLabel")}>
          <button
            class={["btn small", currentStatus === "accepted" && "active"]}
            type="button"
            aria-pressed={currentStatus === "accepted"}
            disabled={sending !== null || hasResponded}
            onclick={() => void respond("accepted")}
          >
            <Icon name="check" size={14} />
            <span>{t("calendar.rsvp.accept")}</span>
          </button>
          <button
            class={["btn small", currentStatus === "tentative" && "active"]}
            type="button"
            aria-pressed={currentStatus === "tentative"}
            disabled={sending !== null || hasResponded}
            onclick={() => void respond("tentative")}
          >
            <span>{t("calendar.rsvp.maybe")}</span>
          </button>
          <button
            class={["btn small", currentStatus === "declined" && "active"]}
            type="button"
            aria-pressed={currentStatus === "declined"}
            disabled={sending !== null || hasResponded}
            onclick={() => void respond("declined")}
          >
            <Icon name="x" size={14} />
            <span>{t("calendar.rsvp.decline")}</span>
          </button>
          {#if sending}
            <span class="sending-note" role="status">{t("calendar.rsvp.sending")}</span>
          {/if}
        </div>
      {/if}

      {#if safeMeetingUrl}
        <a
          class="meeting-link"
          href={safeMeetingUrl}
          rel="noopener noreferrer"
          onclick={handleMeetingClick}
        >
          <Icon name="video" size={14} />
          <span>{t("calendar.meetingLink")}</span>
        </a>
      {/if}
    </div>
  {/if}
</section>

{#if pendingLink}
  <LinkWarningDialog
    shownHost={pendingLink.shownHost}
    realHost={pendingLink.realHost}
    onconfirm={() => {
      linkGate.confirm();
      pendingLink = null;
    }}
    oncancel={() => {
      linkGate.cancel();
      pendingLink = null;
    }}
  />
{/if}

<style>
  .invite-card {
    margin: 0 0 var(--space-4);
    padding: var(--space-3) var(--space-4);
    background: var(--surface-subtle);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-card);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .invite-card.cancelled {
    border-color: var(--status-danger-border);
    background: var(--status-danger-bg);
  }
  .invite-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }
  .invite-title-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  .invite-icon {
    color: var(--action-primary);
    display: inline-flex;
    align-items: center;
  }
  .invite-card.cancelled .invite-icon {
    color: var(--status-danger);
  }
  .invite-title {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    color: var(--text-primary);
    overflow-wrap: anywhere;
  }
  .invite-card.cancelled .invite-title {
    text-decoration: line-through;
  }
  .invite-badges {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    padding: 2px var(--space-2);
    border-radius: var(--radius-pill);
    font-size: var(--text-xs);
    font-weight: 600;
    border: 1px solid var(--border-default);
    background: var(--surface-raised);
    color: var(--text-secondary);
  }
  .pill.success {
    color: var(--status-success);
    background: var(--status-success-bg);
    border-color: var(--status-success-border);
  }
  .pill.warning {
    color: var(--status-warning);
    background: var(--status-warning-bg);
    border-color: var(--border-default);
  }
  .pill.danger {
    color: var(--status-danger);
    background: var(--status-danger-bg);
    border-color: var(--status-danger-border);
  }
  .pill.info {
    color: var(--status-info);
    background: var(--status-info-bg);
    border-color: var(--status-info-border);
  }
  .invite-meta {
    margin: 0;
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: var(--space-1) var(--space-3);
    font-size: var(--text-md);
    line-height: 1.45;
  }
  .invite-meta dt {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    color: var(--text-secondary);
    white-space: nowrap;
  }
  .invite-meta dd {
    margin: 0;
    color: var(--text-primary);
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .attendees {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-2);
  }
  .attendees li {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    font-size: var(--text-sm);
    padding: 1px var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
    border: 1px solid var(--border-subtle);
  }
  .att-status {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
  .att-status.accepted {
    color: var(--status-success);
  }
  .att-status.tentative {
    color: var(--status-warning);
  }
  .att-status.declined {
    color: var(--status-danger);
  }
  .toggle-attendees {
    margin-top: var(--space-1);
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-link);
    font-size: var(--text-xs);
    cursor: pointer;
  }
  .toggle-attendees:hover {
    text-decoration: underline;
  }
  .invite-actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
    padding-top: var(--space-2);
    border-top: 1px solid var(--border-subtle);
  }
  .rsvp-group {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  .rsvp-group .btn.active {
    background: var(--action-primary);
    color: var(--action-primary-text);
    border-color: var(--action-primary);
  }
  .sending-note {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
  .meeting-link {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    border: 1px solid var(--border-default);
    color: var(--text-link);
    font-size: var(--text-sm);
    font-weight: 500;
    text-decoration: none;
  }
  .meeting-link:hover {
    background: var(--action-secondary-hover);
    text-decoration: underline;
  }
</style>
