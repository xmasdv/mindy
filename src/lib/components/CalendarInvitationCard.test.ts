// @vitest-environment happy-dom
import { render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { clearRememberedRsvps } from "#lib/calendar-invitation";
import { setLocale } from "#lib/locale.svelte";
import type { CalendarInvitation } from "#lib/types";

const mocks = vi.hoisted(() => ({
  sendImipReply: vi.fn(),
  openExternal: vi.fn(),
}));

vi.mock("#lib/api", () => ({
  api: { sendImipReply: mocks.sendImipReply },
  openExternal: mocks.openExternal,
}));

import CalendarInvitationCard from "./CalendarInvitationCard.svelte";

function makeInvitation(overrides: Partial<CalendarInvitation> = {}): CalendarInvitation {
  return {
    uid: "evt-100@example.com",
    sequence: 0,
    method: "request",
    summary: "Product Architecture Review",
    start: "2026-05-15T14:00:00Z",
    end: "2026-05-15T15:00:00Z",
    allDay: false,
    organizer: { name: "Alice Smith", email: "alice@example.com" },
    attendees: [
      { name: "Bob Jones", email: "bob@example.com", status: "needsAction" },
      { name: "Carol Diaz", email: "carol@example.com", status: "accepted" },
    ],
    location: "Room 4B",
    meetingUrl: "https://meet.example.com/arch-review",
    ...overrides,
  };
}

beforeEach(() => {
  setLocale("en");
});

afterEach(() => {
  clearRememberedRsvps();
  mocks.sendImipReply.mockReset();
  mocks.openExternal.mockReset();
  setLocale("en");
});

describe("CalendarInvitationCard", () => {
  it("renders invitation metadata, safe meeting link, and sends an Accepted iMIP reply", async () => {
    const user = userEvent.setup();
    mocks.sendImipReply.mockResolvedValue({ answered: "stored" });
    mocks.openExternal.mockResolvedValue(true);

    render(CalendarInvitationCard, {
      props: {
        invitation: makeInvitation(),
        accountId: "acc-1",
        accountEmail: "bob@example.com",
        messageId: "msg-1@example.com",
        source: { accountId: "acc-1", folder: "INBOX", uidValidity: 1, uid: 42 },
      },
    });

    expect(screen.getByText("Product Architecture Review")).toBeTruthy();
    expect(screen.getByText("Alice Smith <alice@example.com>")).toBeTruthy();
    expect(screen.getByText("Room 4B")).toBeTruthy();
    expect(screen.getByText("Carol Diaz")).toBeTruthy();

    const joinLink = screen.getByRole("link", { name: "Join meeting" });
    expect(joinLink.getAttribute("href")).toBe("https://meet.example.com/arch-review");
    await user.click(joinLink);
    expect(mocks.openExternal).toHaveBeenCalledWith("https://meet.example.com/arch-review");

    const acceptBtn = screen.getByRole("button", { name: "Accept" });
    const maybeBtn = screen.getByRole("button", { name: "Maybe" });
    const declineBtn = screen.getByRole("button", { name: "Decline" });

    await user.click(acceptBtn);

    await waitFor(() => {
      expect(mocks.sendImipReply).toHaveBeenCalledWith(
        expect.objectContaining({
          accountId: "acc-1",
          uid: "evt-100@example.com",
          sequence: 0,
          organizerEmail: "alice@example.com",
          response: "accepted",
          inReplyTo: "msg-1@example.com",
        }),
      );
    });

    expect(acceptBtn).toHaveProperty("disabled", true);
    expect(maybeBtn).toHaveProperty("disabled", true);
    expect(declineBtn).toHaveProperty("disabled", true);
    expect(acceptBtn.getAttribute("aria-pressed")).toBe("true");
  });

  it("shows cancelled badge without RSVP buttons when method is cancel", () => {
    render(CalendarInvitationCard, {
      props: {
        invitation: makeInvitation({ method: "cancel", sequence: 2 }),
        accountId: "acc-1",
        accountEmail: "bob@example.com",
      },
    });

    expect(screen.getByText("Cancelled")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Accept" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Maybe" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Decline" })).toBeNull();
  });

  it("shows Updated badge when sequence > 0 and omits unsafe meeting links", () => {
    render(CalendarInvitationCard, {
      props: {
        invitation: makeInvitation({ sequence: 3, meetingUrl: "javascript:alert(1)" }),
        accountId: "acc-1",
        accountEmail: "bob@example.com",
      },
    });

    expect(screen.getByText("Updated")).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Join meeting" })).toBeNull();
  });

  it("renders neutral Spanish labels and RSVP buttons when locale is es-419", async () => {
    setLocale("es-419");
    const user = userEvent.setup();
    mocks.sendImipReply.mockResolvedValue({ answered: "none" });

    render(CalendarInvitationCard, {
      props: {
        invitation: makeInvitation(),
        accountId: "acc-1",
        accountEmail: "bob@example.com",
      },
    });

    expect(screen.getByText("Cuándo")).toBeTruthy();
    expect(screen.getByText("Organizador")).toBeTruthy();
    expect(screen.getByText("Ubicación")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Unirse a la reunión" })).toBeTruthy();

    const maybeBtn = screen.getByRole("button", { name: "Tal vez" });
    await user.click(maybeBtn);

    await waitFor(() => {
      expect(mocks.sendImipReply).toHaveBeenCalledWith(
        expect.objectContaining({ response: "tentative" }),
      );
    });
  });
});
