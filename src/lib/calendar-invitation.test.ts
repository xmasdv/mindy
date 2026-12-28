import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { setLocale } from "./locale.svelte";
import {
  canRespondToInvitation,
  clearRememberedRsvps,
  formatInvitationWhen,
  isSafeMeetingUrl,
  rememberRsvp,
  resolveUserRsvpStatus,
} from "./calendar-invitation";
import type { CalendarInvitation } from "./types";

function sampleInvitation(overrides: Partial<CalendarInvitation> = {}): CalendarInvitation {
  return {
    uid: "evt-1@example.com",
    sequence: 0,
    method: "request",
    summary: "Weekly Sync",
    start: "2026-05-15T14:00:00Z",
    end: "2026-05-15T15:00:00Z",
    allDay: false,
    organizer: { name: "Alice Smith", email: "alice@example.com" },
    attendees: [{ name: "Bob Jones", email: "bob@example.com", status: "needsAction" }],
    location: "Room 4B",
    meetingUrl: "https://meet.example.com/sync",
    ...overrides,
  };
}

beforeEach(() => {
  setLocale("en");
});

afterEach(() => {
  clearRememberedRsvps();
});

describe("calendar-invitation helpers", () => {
  it("allows only https:// meeting URLs without embedded credentials", () => {
    expect(isSafeMeetingUrl("https://meet.example.com/room")).toBe(true);
    expect(isSafeMeetingUrl("http://meet.example.com/room")).toBe(false);
    expect(isSafeMeetingUrl("javascript:alert(1)")).toBe(false);
    expect(isSafeMeetingUrl("file:///etc/passwd")).toBe(false);
    expect(isSafeMeetingUrl("https://user:pass@meet.example.com/room")).toBe(false);
    expect(isSafeMeetingUrl(undefined)).toBe(false);
  });

  it("formats UTC, TZID, and all-day events cleanly", () => {
    const utcText = formatInvitationWhen(sampleInvitation(), "en");
    expect(utcText).toContain("2026");

    const tzText = formatInvitationWhen(
      sampleInvitation({
        start: "2026-07-10T09:30:00",
        end: "2026-07-10T10:45:00",
        timezone: "America/New_York",
      }),
      "en",
    );
    expect(tzText).toContain("2026");

    const singleAllDay = formatInvitationWhen(
      sampleInvitation({
        start: "2026-08-20",
        end: "2026-08-21",
        allDay: true,
      }),
      "en",
    );
    expect(singleAllDay).toContain("All day");
    expect(singleAllDay).not.toContain("–");

    const multiAllDay = formatInvitationWhen(
      sampleInvitation({
        start: "2026-08-20",
        end: "2026-08-23",
        allDay: true,
      }),
      "en",
    );
    expect(multiAllDay).toContain("–");
    expect(multiAllDay).toContain("All day");
  });

  it("resolves RSVP status from session memory first, then attendee list", () => {
    const inv = sampleInvitation();
    expect(resolveUserRsvpStatus(inv, "acc-1", "bob@example.com")).toBe("needsAction");

    rememberRsvp("acc-1", inv.uid, inv.sequence, "accepted");
    expect(resolveUserRsvpStatus(inv, "acc-1", "bob@example.com")).toBe("accepted");

    // A newer sequence clears the old session response match.
    const updated = sampleInvitation({ sequence: 1 });
    expect(resolveUserRsvpStatus(updated, "acc-1", "bob@example.com")).toBe("needsAction");
  });

  it("only allows RSVP responses on active requests with an organizer and account", () => {
    expect(canRespondToInvitation(sampleInvitation(), "acc-1")).toBe(true);
    expect(canRespondToInvitation(sampleInvitation(), undefined)).toBe(false);
    expect(canRespondToInvitation(sampleInvitation({ method: "cancel" }), "acc-1")).toBe(false);
    expect(canRespondToInvitation(sampleInvitation({ method: "reply" }), "acc-1")).toBe(false);
    expect(canRespondToInvitation(sampleInvitation({ organizer: undefined }), "acc-1")).toBe(false);
  });
});
