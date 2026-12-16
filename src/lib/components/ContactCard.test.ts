import { tick } from "svelte";
// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { emptyDraft, formatAddress } from "#lib/format";
import { mail } from "#lib/store.svelte";
import { contacts } from "#lib/stores/contacts.svelte";
import type { Contact } from "#lib/ipc-types.generated";
import ContactCard from "./ContactCard.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
vi.mock("#lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("#lib/api")>()),
  openExternal: vi.fn().mockResolvedValue(true),
  openCallLink: vi.fn().mockResolvedValue(true),
}));

const carlos: Contact = {
  id: "c1", uid: "u-c1", displayName: "Carlos Méndez", given: null, family: null, emails: [{ label: "work", value: "carlos@acme.example" }],
  phones: [{ label: "mobile", value: "011 15 4555-0101" }], org: "ACME", title: "Manager", notes: null, hasPhoto: false, groups: [],
  source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z",
};

function card(overrides: { keyboard?: boolean; anchor?: HTMLElement | null } = {}) {
  return {
    address: { name: "Carlos Méndez", email: "carlos@acme.example" },
    anchor: overrides.anchor ?? null,
    keyboard: overrides.keyboard ?? false,
  };
}

beforeEach(() => {
  contacts.book = { contacts: [carlos], groups: [], frequency: {} };
  contacts.loaded = true;
  contacts.settings = { addOnReply: false, countRecipients: true, defaultCountry: "AR" };
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  mail.composer.setRecipientAdder(null);
  mail.composer.reset();
  contacts.book = { contacts: [], groups: [], frequency: {} };
});

describe("ContactCard", () => {
  it("is a popover, not a dialog over the window: no backdrop, no modal", () => {
    const { container } = render(ContactCard, { props: { card: card(), onclose: () => {} } });
    expect(container.querySelector("dialog")).toBeNull();
    expect(container.querySelector(".backdrop, .overlay")).toBeNull();
    expect(screen.getByRole("dialog", { name: "Carlos Méndez" })).toBeTruthy();
  });

  it("shows the role, the write / call / video / WhatsApp actions and a way to the full record", () => {
    render(ContactCard, { props: { card: card(), onclose: () => {} } });
    expect(screen.getByText("Manager · ACME")).toBeTruthy();
    for (const name of ["Write", "Call", "Video call", "WhatsApp", "Open full record"]) {
      expect(screen.getByRole("button", { name })).toBeTruthy();
    }
  });

  it("closes on Escape", async () => {
    const onclose = vi.fn();
    render(ContactCard, { props: { card: card(), onclose } });
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(onclose).toHaveBeenCalled();
  });

  it("offers Add to message when a composer is open, and adds the address to it", async () => {
    const adder = vi.fn();
    mail.composer.openInline(emptyDraft("acc-1"));
    mail.composer.setRecipientAdder(adder);
    render(ContactCard, { props: { card: card(), onclose: () => {} } });
    expect(screen.queryByRole("button", { name: "Write" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Add to message" }));
    expect(adder).toHaveBeenCalledWith(formatAddress({ name: "Carlos Méndez", email: "carlos@acme.example" }));
  });

  it("takes focus when it was opened from the keyboard, and not when it was opened with the mouse", async () => {
    const { unmount } = render(ContactCard, { props: { card: card({ keyboard: true }), onclose: () => {} } });
    // Focus moves after the card's first tick: wait for that state, not for a timer.
    await vi.waitFor(() => expect(document.activeElement?.getAttribute("aria-label")).toBe("Write"));
    unmount();
    render(ContactCard, { props: { card: card({ keyboard: false }), onclose: () => {} } });
    await tick();
    await tick();
    expect(document.activeElement?.getAttribute("aria-label")).not.toBe("Write");
  });

  it("opens the video menu with Teams and Meet", async () => {
    render(ContactCard, { props: { card: card(), onclose: () => {} } });
    await fireEvent.click(screen.getByRole("button", { name: "Video call" }));
    expect(screen.getByRole("menu", { name: "Video call" })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: "Meet" })).toBeTruthy();
  });
});
