// @vitest-environment happy-dom
import { cleanup, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import type { AddressBook, Contact } from "#lib/ipc-types.generated";
import { contacts } from "#lib/stores/contacts.svelte";
import ContactsView from "./ContactsView.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

function contact(id: string, displayName: string, email: string, extra: Partial<Contact> = {}): Contact {
  return {
    id, uid: `u-${id}`, displayName, given: null, family: null, emails: [{ label: "work", value: email }], phones: [], org: null, title: null,
    notes: null, hasPhoto: false, groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z", ...extra,
  };
}

const BOOK: AddressBook = {
  contacts: [
    contact("1", "Ana García", "ana@acme.example"),
    contact("2", "Susana Ruiz", "susana@mail.example"),
    contact("3", "Núñez Pablo", "pablo@nunez.example"),
  ],
  groups: [],
  frequency: {},
};

function setBook(book: AddressBook, failure: typeof contacts.failure = null) {
  contacts.book = book;
  contacts.failure = failure;
  contacts.loaded = true;
}

beforeEach(() => {
  setBook(BOOK);
  contacts.settings = { addOnReply: false, countRecipients: true, defaultCountry: "AR" };
  vi.spyOn(api, "loadAddressBook").mockResolvedValue(BOOK);
  vi.spyOn(api, "searchAll").mockResolvedValue({ messages: [], next: null } as never);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  contacts.closeEditor();
  setBook({ contacts: [], groups: [], frequency: {} });
});

const rowNames = () => screen.queryAllByRole("option").map((o) => o.querySelector(".name")?.textContent?.trim());
const headers = (container: HTMLElement) => [...container.querySelectorAll(".letter")].map((h) => h.textContent?.trim());

/** The owner's case: one person with ten addresses; the first one is the principal address. */
const TEN_MAILS = Array.from({ length: 10 }, (_, i) => ({ label: "work", value: `carlos${i}@acme.example` }));
const withTen = () => contact("9", "Carlos Méndez", "carlos0@acme.example", { emails: TEN_MAILS });

describe("ContactsView list", () => {
  it("groups the list under letter headers, with accents folded (Núñez sits under N)", () => {
    const { container } = render(ContactsView);
    expect(headers(container)).toEqual(["A", "N", "S"]);
    expect(rowNames()).toEqual(["Ana García", "Núñez Pablo", "Susana Ruiz"]);
  });

  it("puts Favorites and Frequent first, and lists them under their letter too", () => {
    contacts.book = {
      ...BOOK,
      contacts: BOOK.contacts.map((c) => (c.id === "3" ? { ...c, favorite: true } : c)),
      frequency: { "ana@acme.example": { sent: 5, last: "2026-12-01T00:00:00Z" } },
    };
    const { container } = render(ContactsView);
    expect(headers(container)).toEqual(["Favorites", "Frequent", "A", "N", "S"]);
    expect(rowNames()).toEqual(["Núñez Pablo", "Ana García", "Ana García", "Núñez Pablo", "Susana Ruiz"]);
  });

  it("asks before selecting another person while the open form has unsaved changes", async () => {
    const user = userEvent.setup();
    render(ContactsView);
    await user.click(screen.getByRole("option", { name: /Ana García/ }));
    await user.click(screen.getAllByRole("button", { name: "More actions" }).at(-1) as HTMLElement);
    await user.click(screen.getByRole("menuitem", { name: "Edit" }));
    await user.type(screen.getByRole("textbox", { name: "Name" }), "!");
    await user.click(screen.getByRole("option", { name: /Susana Ruiz/ }));
    const ask = screen.getByRole("alertdialog", { name: "Save changes?" });
    expect((screen.getByRole("textbox", { name: "Name" }) as HTMLInputElement).value).toBe("Ana García!");
    await user.click(within(ask).getByRole("button", { name: "Discard" }));
    expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("selects another person at once when nothing is unsaved", async () => {
    const user = userEvent.setup();
    render(ContactsView);
    await user.click(screen.getByRole("option", { name: /Ana García/ }));
    await user.click(screen.getAllByRole("button", { name: "More actions" }).at(-1) as HTMLElement);
    await user.click(screen.getByRole("menuitem", { name: "Edit" }));
    await user.click(screen.getByRole("option", { name: /Susana Ruiz/ }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
  });

  it("highlights the matched text while searching, without letter headers", async () => {
    const user = userEvent.setup();
    const { container } = render(ContactsView);
    await user.type(screen.getByRole("combobox", { name: "Search contacts" }), "nunez");
    expect(headers(container)).toEqual([]);
    expect(rowNames()).toEqual(["Núñez Pablo"]);
    expect(container.querySelector(".name mark")?.textContent).toBe("Núñez");
  });
});

describe("ContactsView keyboard", () => {
  it("focuses the search, moves with the arrows, selects with Enter and shows the person on the right", async () => {
    const user = userEvent.setup();
    render(ContactsView);
    const search = screen.getByRole("combobox", { name: "Search contacts" });
    await user.click(search);
    await user.keyboard("{ArrowDown}");
    expect(screen.getAllByRole("option")[1].getAttribute("aria-selected")).toBe("true");
    await user.keyboard("{Enter}");
    expect(screen.getByRole("heading", { level: 2, name: "Núñez Pablo" })).toBeTruthy();
  });

  it("starts a search with the slash key without typing the slash into the field", async () => {
    const user = userEvent.setup();
    render(ContactsView);
    (document.activeElement as HTMLElement | null)?.blur();
    await user.keyboard("/");
    expect(document.activeElement).toBe(screen.getByRole("combobox", { name: "Search contacts" }));
  });

  it("clears the search with Escape", async () => {
    const user = userEvent.setup();
    render(ContactsView);
    const search = screen.getByRole("combobox", { name: "Search contacts" });
    await user.type(search, "ana");
    await user.keyboard("{Escape}");
    expect((search as HTMLInputElement).value).toBe("");
    expect(rowNames()).toHaveLength(3);
  });
});

describe("ContactsView states", () => {
  it("explains a search with no match and clears it from there", async () => {
    const user = userEvent.setup();
    const { container } = render(ContactsView);
    await user.type(screen.getByRole("combobox", { name: "Search contacts" }), "zzz");
    expect(screen.getByText("No contacts match “zzz”")).toBeTruthy();
    const empty = container.querySelector(".empty") as HTMLElement;
    await user.click(within(empty).getByRole("button", { name: "Clear search" }));
    expect(rowNames()).toHaveLength(3);
  });

  it("shows an illustrated empty book with one action to add a contact", async () => {
    setBook({ contacts: [], groups: [], frequency: {} });
    const user = userEvent.setup();
    render(ContactsView);
    expect(screen.getByText("No contacts yet")).toBeTruthy();
    const empty = document.querySelector(".empty") as HTMLElement;
    await user.click(within(empty).getByRole("button", { name: "New contact" }));
    expect(contacts.editor).toEqual({ id: null, prefill: null });
    // The form opens in the detail pane, which the empty state hides.
    expect(document.querySelector(".panes")?.classList.contains("solo")).toBe(false);
    expect(document.querySelector(".detail-pane form.editor.inline")).toBeTruthy();
  });

  it("shows skeleton rows while the book loads without collapsing the list pane", () => {
    contacts.loaded = false;
    const { container } = render(ContactsView);
    expect(screen.getByRole("list", { name: "Loading contacts…" }).getAttribute("aria-busy")).toBe("true");
    expect(container.querySelector(".panes")?.classList.contains("solo")).toBe(false);
  });

  it("opens the editor in the pane when a contact is edited, not in a dialog", async () => {
    contacts.openEditor("1");
    const { container } = render(ContactsView);
    expect(container.querySelector(".detail-pane form.editor.inline")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows the plain-text export warning before exporting the whole book", async () => {
    const exportSpy = vi.spyOn(api, "exportContacts").mockResolvedValue({ written: 3 });
    const user = userEvent.setup();
    render(ContactsView);
    await user.click(screen.getAllByRole("button", { name: "More actions" })[0]);
    await user.click(screen.getByRole("menuitem", { name: "vCard 4.0" }));
    const ask = screen.getByRole("alertdialog", { name: /Export contacts/ });
    expect(ask.textContent).toContain("plain text");
    expect(exportSpy).not.toHaveBeenCalled();
    await user.click(within(ask).getByRole("button", { name: "Export contacts" }));
    expect(exportSpy).toHaveBeenCalledWith(null, "4.0");
  });
});

describe("ContactsView with many addresses", () => {
  it("shows the principal address and +9 on the row of a person with ten", () => {
    setBook({ ...BOOK, contacts: [...BOOK.contacts, withTen()] });
    render(ContactsView);
    const row = screen.getByRole("option", { name: /Carlos Méndez/ });
    expect(within(row).getByText("carlos0@acme.example")).toBeTruthy();
    expect(within(row).getByText("+9")).toBeTruthy();
  });

  it("does not add a count to a person with one address", () => {
    render(ContactsView);
    const row = screen.getByRole("option", { name: /Ana García/ });
    expect(row.querySelector(".more")).toBeNull();
  });

  it("finds the person by a secondary address and shows that address on the row", async () => {
    const user = userEvent.setup();
    setBook({ ...BOOK, contacts: [...BOOK.contacts, withTen()] });
    const { container } = render(ContactsView);
    await user.type(screen.getByRole("combobox", { name: "Search contacts" }), "carlos7");
    const rows = container.querySelectorAll<HTMLElement>("li.row");
    expect(rows).toHaveLength(1);
    expect(rows[0].querySelector(".name")?.textContent).toContain("Carlos Méndez");
    expect(rows[0].querySelector(".mail")?.textContent).toBe("carlos7@acme.example+9");
  });
});

describe("ContactsView with a large imported book", () => {
  it("virtualizes 2,024 contacts so only the visible slice mounts and does not fetch offscreen photos", () => {
    const photoSpy = vi.spyOn(api, "getContactPhoto").mockResolvedValue(null);
    const large: Contact[] = Array.from({ length: 2024 }, (_, i) =>
      contact(`c-${i}`, `Contact ${String(i).padStart(4, "0")}`, `c${i}@example.test`, {
        hasPhoto: true,
        phones:
          i === 0
            ? [
                { label: "mobile", value: "+54 11 4555-0101" },
                { label: "work", value: "+54 11 4555-0101" },
              ]
            : [],
      }),
    );
    setBook({ contacts: large, groups: [], frequency: {} });
    render(ContactsView);
    const renderedRows = screen.getAllByRole("option");
    expect(renderedRows.length).toBeGreaterThan(0);
    expect(renderedRows.length).toBeLessThan(80);
    expect(photoSpy.mock.calls.length).toBeLessThan(80);
    expect(screen.getByText("2024 contacts")).toBeTruthy();
  });
});

