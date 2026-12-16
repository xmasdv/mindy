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
    notes: null, hasPhoto: false, groups: [], source: { kind: "local" }, etag: null, readOnly: false, updated: "2026-12-01T00:00:00Z", ...extra,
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
  vi.spyOn(api, "loadAddressBook").mockResolvedValue(BOOK);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  setBook({ contacts: [], groups: [], frequency: {} });
});

const rowNames = () => screen.queryAllByRole("option").map((o) => o.querySelector(".name")?.textContent);

describe("ContactsView", () => {
  it("focuses the search field and filters the list as you type, ignoring accents", async () => {
    const user = userEvent.setup();
    render(ContactsView);
    const search = screen.getByRole("combobox", { name: "Search contacts" });
    await vi.waitFor(() => expect(document.activeElement).toBe(search));
    expect(rowNames()).toEqual(["Ana García", "Núñez Pablo", "Susana Ruiz"]);
    await user.type(search, "nunez");
    expect(rowNames()).toEqual(["Núñez Pablo"]);
  });

  it("Arrow keys move the highlighted row, Enter opens its card, Escape clears the search", async () => {
    const user = userEvent.setup();
    render(ContactsView);
    const search = screen.getByRole("combobox", { name: "Search contacts" });
    await user.type(search, "ana");
    expect(rowNames()).toEqual(["Ana García", "Susana Ruiz"]);
    await user.keyboard("{ArrowDown}");
    expect(screen.getAllByRole("option")[1].getAttribute("aria-selected")).toBe("true");
    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(screen.getAllByRole("option")[1].getAttribute("aria-selected")).toBe("true");
    await user.keyboard("{ArrowUp}{Enter}");
    const card = await screen.findByRole("dialog", { name: "Ana García" });
    expect(within(card).getByText("ana@acme.example")).toBeTruthy();
  });

  it("Escape clears a typed search and leaves the list showing everyone", async () => {
    const user = userEvent.setup();
    render(ContactsView);
    const search = screen.getByRole("combobox", { name: "Search contacts" }) as HTMLInputElement;
    await user.type(search, "zzz");
    expect(screen.getByText(/No contacts match/)).toBeTruthy();
    await user.keyboard("{Escape}");
    expect(search.value).toBe("");
    expect(rowNames()).toHaveLength(3);
  });

  it("typing with focus off the fields starts a search", async () => {
    const user = userEvent.setup();
    render(ContactsView);
    const search = screen.getByRole("combobox", { name: "Search contacts" }) as HTMLInputElement;
    (document.activeElement as HTMLElement | null)?.blur();
    await user.keyboard("nu");
    expect(search.value).toBe("nu");
    expect(document.activeElement).toBe(search);
    expect(rowNames()).toEqual(["Núñez Pablo"]);
  });

  it("explains an empty book and offers no list", () => {
    setBook({ contacts: [], groups: [], frequency: {} });
    render(ContactsView);
    expect(screen.getByText("No contacts yet")).toBeTruthy();
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("explains a search with no match and clears it from there", async () => {
    const user = userEvent.setup();
    render(ContactsView);
    await user.type(screen.getByRole("combobox", { name: "Search contacts" }), "zzz");
    expect(screen.getByText("No contacts match “zzz”")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Clear search" }));
    expect(rowNames()).toHaveLength(3);
  });

  it("shows an unreadable book as an error with an explicit reset that asks first", async () => {
    const user = userEvent.setup();
    const erase = vi.spyOn(api, "eraseContacts").mockResolvedValue(null);
    setBook({ contacts: [], groups: [], frequency: {} }, { detail: "unreadable", message: "unreadable" });
    render(ContactsView);
    expect(screen.getByRole("alert").textContent).toContain("can't be opened");
    await user.click(screen.getByRole("button", { name: "Reset contacts" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Reset contacts?" });
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(erase).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Reset contacts" }));
    await user.click(within(await screen.findByRole("alertdialog", { name: "Reset contacts?" })).getByRole("button", { name: "Reset contacts" }));
    expect(erase).toHaveBeenCalledTimes(1);
  });
});
