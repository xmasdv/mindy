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

  it("writes through a standalone compose window and never leaves an inline composer stuck open", async () => {
    const composeTo = vi.spyOn(mail, "composeTo").mockImplementation(() => {});
    const onclose = vi.fn();
    render(ContactCard, { props: { card: card(), onclose } });
    await fireEvent.click(screen.getByRole("button", { name: "Write" }));
    expect(composeTo).toHaveBeenCalledWith({ name: "Carlos Méndez", email: "carlos@acme.example" });
    expect(mail.composer.inlineOpen).toBe(false);
    expect(onclose).toHaveBeenCalledOnce();
  });

  it("hides Open full record for an unknown sender and keeps Add to contacts reachable even while composing", () => {
    mail.composer.openInline(emptyDraft("acc-1"));
    const unknown = { address: { name: "Nuevo Usuario", email: "nuevo@example.com" }, anchor: null, keyboard: false };
    render(ContactCard, { props: { card: unknown, onclose: () => {} } });
    expect(screen.queryByRole("button", { name: "Open full record" })).toBeNull();
    expect(screen.getByRole("button", { name: "Add to message" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add to contacts" })).toBeTruthy();
  });

  it("recognizes an existing contact by normalized name when the email is new and offers adding the address to it", async () => {
    const liliana: Contact = {
      ...carlos,
      id: "c-liliana",
      uid: "u-liliana",
      displayName: "Liliana Sánchez",
      emails: [{ label: "personal", value: "lili@gmail.example" }],
    };
    contacts.book = { contacts: [carlos, liliana], groups: [], frequency: {} };
    const openEditor = vi.spyOn(contacts, "openEditor");
    const sender = {
      address: { name: "Liliana Sanchez", email: "liliana@dvdistribuidora.com.ar" },
      anchor: null,
      keyboard: false,
    };
    render(ContactCard, { props: { card: sender, onclose: () => {} } });
    expect(screen.queryByRole("button", { name: "Open full record" })).toBeNull();
    expect(screen.getByText(/Liliana Sánchez.*another address/i)).toBeTruthy();
    expect(screen.getByRole("button", { name: "New contact" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Add to Liliana Sánchez" }));
    expect(openEditor).toHaveBeenCalledWith("c-liliana", sender.address);
  });

  it("offers a disambiguation menu when multiple contacts share the sender's name", async () => {
    const l1: Contact = { ...carlos, id: "l1", uid: "u-l1", displayName: "Liliana Sánchez", emails: [{ label: "work", value: "l1@a.example" }] };
    const l2: Contact = { ...carlos, id: "l2", uid: "u-l2", displayName: "Liliana Sanchez", emails: [{ label: "work", value: "l2@b.example" }] };
    contacts.book = { contacts: [l1, l2], groups: [], frequency: {} };
    const openEditor = vi.spyOn(contacts, "openEditor");
    const sender = {
      address: { name: "Liliana Sanchez", email: "liliana@dvdistribuidora.com.ar" },
      anchor: null,
      keyboard: false,
    };
    render(ContactCard, { props: { card: sender, onclose: () => {} } });
    expect(screen.queryByRole("button", { name: "Open full record" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Add to existing" }));
    const menu = screen.getByRole("menu", { name: "Add to existing" });
    expect(menu.textContent).toContain("l1@a.example");
    expect(menu.textContent).toContain("l2@b.example");
    await fireEvent.click(screen.getByRole("menuitem", { name: /l2@b\.example/ }));
    expect(openEditor).toHaveBeenCalledWith("l2", sender.address);
  });
});
