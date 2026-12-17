// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api, openExternal } from "#lib/api";
import { mail } from "#lib/store.svelte";
import type { Contact } from "#lib/ipc-types.generated";
import { contacts } from "#lib/stores/contacts.svelte";
import ContactDetail from "./ContactDetail.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
// Links leave the app: the tests only check which link is opened.
vi.mock("#lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("#lib/api")>()),
  openExternal: vi.fn().mockResolvedValue(true),
  openCallLink: vi.fn().mockResolvedValue(true),
}));

function person(overrides: Partial<Contact> = {}): Contact {
  return {
    id: "11111111-1111-4111-8111-111111111111", uid: "u-1", displayName: "Carlos Méndez", given: "Carlos", family: "Méndez",
    emails: [{ label: "work", value: "carlos@acme.example" }], phones: [], org: null, title: null, notes: null, hasPhoto: false,
    groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z", ...overrides,
  };
}
const address = { name: "Carlos Méndez", email: "carlos@acme.example" };

beforeEach(() => {
  contacts.settings = { addOnReply: false, countRecipients: true, defaultCountry: "AR" };
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("ContactDetail actions", () => {
  it("shows Write, Call, Video, WhatsApp and More as round buttons in that order", () => {
    render(ContactDetail, {
      props: { address, contact: person({ phones: [{ label: "mobile", value: "011 15 4555-0101" }] }), recent: [] },
    });
    const bar = screen.getByRole("toolbar", { name: "Actions" });
    const names = within(bar).getAllByRole("button").map((b) => b.getAttribute("aria-label") ?? b.textContent?.trim());
    expect(names).toEqual(["Write", "Call", "Video call", "WhatsApp", "More actions"]);
  });

  it("opens Teams chat, Teams call and Meet from the video menu", async () => {
    render(ContactDetail, { props: { address, contact: person(), recent: [] } });
    await fireEvent.click(screen.getByRole("button", { name: "Video call" }));
    const menu = screen.getByRole("menu", { name: "Video call" });
    expect(within(menu).getAllByRole("menuitem").map((i) => i.textContent?.trim())).toEqual(["Chat in Teams", "Video call in Teams", "Meet"]);
    await fireEvent.click(within(menu).getByRole("menuitem", { name: "Video call in Teams" }));
    expect(openExternal).toHaveBeenCalledWith(expect.stringContaining("teams.microsoft.com/l/call/0/0?users=carlos%40acme.example"));
  });

  it("keeps edit, export and delete in the More menu for a person in the book", async () => {
    render(ContactDetail, { props: { address, contact: person(), recent: [] } });
    await fireEvent.click(screen.getByRole("button", { name: "More actions" }));
    const menu = screen.getByRole("menu", { name: "More actions" });
    expect(within(menu).getAllByRole("menuitem").map((i) => i.textContent?.trim())).toEqual(["Edit", "Export vCard", "See all their emails", "Delete contact"]);
  });

  it("offers adding to contacts only for a sender who is not in the book", async () => {
    render(ContactDetail, { props: { address, contact: null, recent: [] } });
    expect(screen.queryByRole("button", { name: "Call" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "More actions" }));
    expect(within(screen.getByRole("menu", { name: "More actions" })).getByRole("menuitem", { name: "Add to contacts" })).toBeTruthy();
  });

  it("writes through a standalone compose window when not remote instead of openInline", async () => {
    const composeTo = vi.spyOn(mail, "composeTo").mockImplementation(() => {});
    render(ContactDetail, { props: { address, contact: person(), recent: [] } });
    await fireEvent.click(screen.getByRole("button", { name: "Write" }));
    expect(composeTo).toHaveBeenCalledWith(address);
    expect(mail.composer.inlineOpen).toBe(false);
  });

  it("shows the plain-text warning before exporting a single contact vCard", async () => {
    const exportSpy = vi.spyOn(api, "exportContacts").mockResolvedValue({ written: 1 });
    render(ContactDetail, { props: { address, contact: person(), recent: [] } });
    await fireEvent.click(screen.getByRole("button", { name: "More actions" }));
    await fireEvent.click(within(screen.getByRole("menu", { name: "More actions" })).getByRole("menuitem", { name: "Export vCard" }));
    const ask = screen.getByRole("alertdialog", { name: "Export vCard" });
    expect(ask.textContent).toContain("plain text");
    expect(exportSpy).not.toHaveBeenCalled();
    await fireEvent.click(within(ask).getByRole("button", { name: "Export vCard" }));
    expect(exportSpy).toHaveBeenCalledWith(["11111111-1111-4111-8111-111111111111"], "4.0");
  });
});

describe("ContactDetail fields", () => {
  it("shows phones in the display format with inline call and WhatsApp buttons", () => {
    render(ContactDetail, { props: { address, contact: person({ phones: [{ label: "mobile", value: "011 15 4555-0101" }] }), recent: [] } });
    expect(screen.getByText("+54 9 11 4555-0101")).toBeTruthy();
    expect(screen.getByText("Mobile")).toBeTruthy();
    expect(screen.getAllByRole("button", { name: "Call" }).length).toBeGreaterThan(1);
  });

  it("copies a value from its copy button", async () => {
    const write = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
    render(ContactDetail, { props: { address, contact: person(), recent: [] } });
    await fireEvent.click(screen.getByRole("button", { name: "Copy: carlos@acme.example" }));
    expect(write).toHaveBeenCalledWith("carlos@acme.example");
  });

  it("counts down to the next birthday", () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 11, 16, 10));
    render(ContactDetail, { props: { address, contact: person({ birthday: "--12-18" }), recent: [] } });
    expect(screen.getByText("December 18 · birthday in 2 days")).toBeTruthy();
  });

  it("groups filled fields under Contact, Work, Personal and More, and hides empty groups", () => {
    render(ContactDetail, { props: { address, contact: person({ org: "ACME", title: "Manager", nickname: "Car" }), recent: [] } });
    expect(screen.getByRole("heading", { name: /Contact/ })).toBeTruthy();
    expect(screen.getByRole("heading", { name: /Work/ })).toBeTruthy();
    expect(screen.getByRole("heading", { name: /Personal/ })).toBeTruthy();
    expect(screen.queryByRole("heading", { name: /More/ })).toBeNull();
  });

  it("renders without crashing when imported contact fields contain duplicate values", () => {
    const duplicate = person({
      emails: [
        { label: "work", value: "carlos@acme.example" },
        { label: "home", value: "carlos@acme.example" },
      ],
      phones: [
        { label: "mobile", value: "+54 11 4555-0101" },
        { label: "work", value: "+54 11 4555-0101" },
      ],
      websites: [
        { label: "work", value: "https://acme.example" },
        { label: "home", value: "https://acme.example" },
      ],
      addresses: [
        { label: "work", street: "Av. Corrientes 123", city: "CABA", region: "", postalCode: "", country: "AR" },
        { label: "work", street: "Av. Corrientes 123", city: "CABA", region: "", postalCode: "", country: "AR" },
      ],
      handles: [
        { label: "teams", value: "@carlos" },
        { label: "teams", value: "@carlos" },
      ],
      related: [
        { label: "spouse", name: "Ana" },
        { label: "spouse", name: "Ana" },
      ],
    });
    render(ContactDetail, { props: { address, contact: duplicate, recent: [] } });
    expect(screen.getAllByText("carlos@acme.example")).toHaveLength(2);
    expect(screen.getAllByText("+54 11 4555-0101")).toHaveLength(2);
    expect(screen.getAllByText("https://acme.example")).toHaveLength(2);
  });
});

describe("ContactDetail favourites and recent mail", () => {
  it("stars the person through the book and shows the star as pressed", async () => {
    const id = "11111111-1111-4111-8111-111111111111";
    contacts.book = { contacts: [person()], groups: [], frequency: {} };
    vi.spyOn(api, "saveContact").mockImplementation(async (c) => {
      contacts.book = { ...contacts.book, contacts: [c] };
      return c;
    });
    render(ContactDetail, { props: { address, contact: person(), recent: [] } });
    await fireEvent.click(screen.getByRole("button", { name: "Add to favorites" }));
    await waitFor(() => expect(contacts.isFavorite(id)).toBe(true));
    expect(screen.getByRole("button", { name: "Remove from favorites" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("lists the latest mail and opens the one that is clicked", async () => {
    const open = vi.fn();
    render(ContactDetail, {
      props: { address, contact: person(), recent: [{ id: "m1", subject: "Propuesta Q1", date: "2026-12-10T12:00:00Z", open }] },
    });
    await fireEvent.click(screen.getByRole("button", { name: /Propuesta Q1/ }));
    expect(open).toHaveBeenCalledOnce();
    expect(screen.getByRole("button", { name: /See all their emails/ })).toBeTruthy();
  });

  it("says so when there is no recent mail", () => {
    render(ContactDetail, { props: { address, contact: person(), recent: [] } });
    expect(screen.getByText("No recent messages from this person in your mail.")).toBeTruthy();
  });
});
