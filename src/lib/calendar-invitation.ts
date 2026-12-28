// Pure helpers and in-memory session response tracking for inline `.ics` calendar invitations.
import { t } from "#lib/i18n";
import { currentLocale } from "#lib/locale.svelte";
import type { CalendarInvitation, CalendarPerson, CalendarRsvpStatus, ImipResponse } from "./types";

/** In-memory session map of RSVP responses sent in this app session (never written to disk). */
const sessionResponses = new Map<string, ImipResponse>();

export function rsvpSessionKey(accountId: string, uid: string, sequence: number): string {
  return `${accountId}\0${uid}\0${sequence}`;
}

export function rememberRsvp(accountId: string, uid: string, sequence: number, response: ImipResponse): void {
  sessionResponses.set(rsvpSessionKey(accountId, uid, sequence), response);
}

export function getRememberedRsvp(accountId: string, uid: string, sequence: number): ImipResponse | null {
  return sessionResponses.get(rsvpSessionKey(accountId, uid, sequence)) ?? null;
}

export function clearRememberedRsvps(): void {
  sessionResponses.clear();
}

/** Defense-in-depth check: only `https://` URLs without embedded credentials are accepted. */
export function isSafeMeetingUrl(raw: string | undefined | null): raw is string {
  if (!raw) return false;
  try {
    const parsed = new URL(raw);
    return parsed.protocol === "https:" && Boolean(parsed.hostname) && !parsed.username && !parsed.password;
  } catch {
    return false;
  }
}

/**
 * Converts a wall-clock ISO string (`YYYY-MM-DDTHH:MM:SS`) in a given IANA
 * timezone into an exact UTC `Date`, or returns `null` if the timezone is not
 * recognized by `Intl.DateTimeFormat`.
 */
function zonedWallClockToDate(iso: string, timeZone: string): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})$/.exec(iso);
  if (!m) return null;
  const [, y, mo, d, h, mi, s] = m.map(Number);
  const utcGuess = Date.UTC(y, mo - 1, d, h, mi, s);
  try {
    const fmt = new Intl.DateTimeFormat("en-US", {
      timeZone,
      hourCycle: "h23",
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
    const parts = Object.fromEntries(fmt.formatToParts(new Date(utcGuess)).map((p) => [p.type, p.value]));
    const asUtc = Date.UTC(
      Number(parts.year),
      Number(parts.month) - 1,
      Number(parts.day),
      Number(parts.hour),
      Number(parts.minute),
      Number(parts.second),
    );
    const offsetMs = asUtc - utcGuess;
    return new Date(utcGuess - offsetMs);
  } catch {
    return null;
  }
}

function parseAllDayDate(iso: string): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!m) return null;
  return new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
}

function parseEventInstant(iso: string, timezone?: string): { date: Date | null; fallbackTz?: string } {
  if (/[zZ]$|[+-]\d{2}:\d{2}$/.test(iso)) {
    const d = new Date(iso);
    return { date: Number.isNaN(d.getTime()) ? null : d };
  }
  if (timezone) {
    const resolved = zonedWallClockToDate(iso, timezone);
    if (resolved) return { date: resolved };
    const fallback = new Date(iso);
    return { date: Number.isNaN(fallback.getTime()) ? null : fallback, fallbackTz: timezone };
  }
  const d = new Date(iso);
  return { date: Number.isNaN(d.getTime()) ? null : d };
}

function sameLocalDay(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

/** Formats an invitation's date/time range in the user's local timezone and active locale. */
export function formatInvitationWhen(invitation: CalendarInvitation, locale = currentLocale()): string {
  if (invitation.allDay) {
    const start = parseAllDayDate(invitation.start);
    if (!start) return invitation.start;
    const dateFmt = new Intl.DateTimeFormat(locale, { weekday: "short", month: "short", day: "numeric", year: "numeric" });
    if (invitation.end) {
      const exclusiveEnd = parseAllDayDate(invitation.end);
      if (exclusiveEnd) {
        const inclusiveEnd = new Date(exclusiveEnd.getFullYear(), exclusiveEnd.getMonth(), exclusiveEnd.getDate() - 1);
        if (inclusiveEnd.getTime() > start.getTime()) {
          return `${dateFmt.format(start)} – ${dateFmt.format(inclusiveEnd)} · ${t("calendar.allDay")}`;
        }
      }
    }
    return `${dateFmt.format(start)} · ${t("calendar.allDay")}`;
  }

  const startRes = parseEventInstant(invitation.start, invitation.timezone);
  if (!startRes.date) return invitation.start;

  const dateFmt = new Intl.DateTimeFormat(locale, { weekday: "short", month: "short", day: "numeric", year: "numeric" });
  const timeFmt = new Intl.DateTimeFormat(locale, { hour: "numeric", minute: "2-digit" });

  let result: string;
  if (invitation.end) {
    const endRes = parseEventInstant(invitation.end, invitation.timezone);
    if (endRes.date) {
      if (sameLocalDay(startRes.date, endRes.date)) {
        result = `${dateFmt.format(startRes.date)}, ${timeFmt.format(startRes.date)} – ${timeFmt.format(endRes.date)}`;
      } else {
        result = `${dateFmt.format(startRes.date)}, ${timeFmt.format(startRes.date)} – ${dateFmt.format(endRes.date)}, ${timeFmt.format(endRes.date)}`;
      }
    } else {
      result = `${dateFmt.format(startRes.date)}, ${timeFmt.format(startRes.date)}`;
    }
  } else {
    result = `${dateFmt.format(startRes.date)}, ${timeFmt.format(startRes.date)}`;
  }

  if (startRes.fallbackTz) {
    result += ` (${startRes.fallbackTz})`;
  }
  return result;
}

export function formatCalendarPerson(person: CalendarPerson): string {
  return person.name ? `${person.name} <${person.email}>` : person.email;
}

/** Finds the current user's RSVP status from session state or the invitation's attendee list. */
export function resolveUserRsvpStatus(
  invitation: CalendarInvitation,
  accountId: string | undefined,
  accountEmail: string | undefined,
): CalendarRsvpStatus | null {
  if (accountId) {
    const remembered = getRememberedRsvp(accountId, invitation.uid, invitation.sequence);
    if (remembered) return remembered;
  }
  if (!accountEmail) return null;
  const target = accountEmail.trim().toLowerCase();
  const match = invitation.attendees.find((a) => a.email.trim().toLowerCase() === target);
  return match?.status ?? null;
}

/** True when RSVP buttons can be shown (active REQUEST with an organizer and a live account). */
export function canRespondToInvitation(invitation: CalendarInvitation, accountId: string | undefined): boolean {
  return Boolean(accountId) && invitation.method === "request" && Boolean(invitation.organizer?.email);
}
