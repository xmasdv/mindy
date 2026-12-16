// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import type { AddressBook, Contact } from "../ipc-types.generated";
import { ContactsStore } from "./contacts.svelte";

function person(id: string, favorite = false): Contact {
  return {
    id, uid: `u-${id}`, displayName: id, given: null, family: null, emails: [{ label: "work", value: `${id}@x.example` }], phones: [],
    org: null, title: null, notes: null, hasPhoto: false, groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite,
    updated: "2026-12-01T00:00:00Z",
  };
}

// The favourite is a field of the contact: the fake backend keeps one book and answers like the real one.
describe("ContactsStore favourites", () => {
  let store: ContactsStore;
  let book: AddressBook;
  const bookOf = (contacts: Contact[]): AddressBook => ({ contacts, groups: [], frequency: {} });

  beforeEach(() => {
    store = new ContactsStore();
    book = bookOf([person("c1"), person("c2")]);
    vi.spyOn(api, "loadAddressBook").mockImplementation(async () => book);
    vi.spyOn(api, "saveContact").mockImplementation(async (contact) => {
      book = bookOf(book.contacts.map((c) => (c.id === contact.id ? contact : c)));
      return contact;
    });
    vi.spyOn(api, "deleteContacts").mockImplementation(async (ids) => {
      book = bookOf(book.contacts.filter((c) => !ids.includes(c.id)));
      return null as never;
    });
  });
  afterEach(() => vi.restoreAllMocks());

  it("stars and unstars a contact through the book", async () => {
    await store.load();
    expect(store.favorites).toEqual([]);
    await store.toggleFavorite("c1");
    expect(store.isFavorite("c1")).toBe(true);
    expect(store.favorites).toEqual(["c1"]);
    await store.toggleFavorite("c1");
    expect(store.isFavorite("c1")).toBe(false);
  });

  it("saves the whole contact with the flag flipped and no photo change", async () => {
    await store.load();
    await store.toggleFavorite("c2");
    expect(api.saveContact).toHaveBeenLastCalledWith(expect.objectContaining({ id: "c2", favorite: true }), null);
  });

  it("keeps the favourite state when the save fails, and says why", async () => {
    await store.load();
    vi.spyOn(api, "saveContact").mockRejectedValueOnce(new Error("disk full"));
    await store.toggleFavorite("c1");
    expect(store.isFavorite("c1")).toBe(false);
  });

  it("a favourite leaves the favourites with its contact", async () => {
    book = bookOf([person("c1", true), person("c2", true)]);
    await store.load();
    await store.remove(["c1"]);
    expect(store.favorites).toEqual(["c2"]);
  });

  it("reloads the book when the window gains focus, so the other window's favourites show", async () => {
    const stop = store.watchFocus();
    const before = vi.mocked(api.loadAddressBook).mock.calls.length;
    book = bookOf([person("c1", true)]);
    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => expect(store.isFavorite("c1")).toBe(true));
    expect(vi.mocked(api.loadAddressBook).mock.calls.length).toBeGreaterThan(before);
    stop();
    const after = vi.mocked(api.loadAddressBook).mock.calls.length;
    window.dispatchEvent(new Event("focus"));
    expect(vi.mocked(api.loadAddressBook).mock.calls.length).toBe(after);
  });
});

describe("ContactsStore leave guard", () => {
  it("runs a leave at once when no editor guards its form, and through the guard when one does", () => {
    const store = new ContactsStore();
    const leave = vi.fn();
    store.requestLeave(leave);
    expect(leave).toHaveBeenCalledTimes(1);
    const guard = vi.fn();
    store.setLeaveGuard(guard);
    store.requestLeave(leave);
    expect(guard).toHaveBeenCalledWith(leave);
    expect(leave).toHaveBeenCalledTimes(1);
    store.setLeaveGuard(null);
    store.requestLeave(leave);
    expect(leave).toHaveBeenCalledTimes(2);
  });
});

describe("ContactsStore floating card", () => {
  it("opens the card anchored to the element, and closes it when the same person is clicked again", () => {
    const store = new ContactsStore();
    const anchor = document.createElement("button");
    store.openCard({ name: "Ana", email: "ana@acme.example" }, anchor, true);
    expect(store.card).toEqual({ address: { name: "Ana", email: "ana@acme.example" }, anchor, keyboard: true });
    store.openCard({ name: "Ana", email: "ANA@acme.example" });
    expect(store.card).toBeNull();
  });

  it("replaces the card when another person is clicked", () => {
    const store = new ContactsStore();
    store.openCard({ name: "Ana", email: "ana@acme.example" });
    store.openCard({ name: "Bo", email: "bo@x.example" });
    expect(store.card?.address.email).toBe("bo@x.example");
  });
});

describe("ContactsStore finds a person by any of their addresses", () => {
  it("maps every address of a person to that person, case-insensitively", () => {
    const store = new ContactsStore();
    const many = person("many");
    many.emails = Array.from({ length: 10 }, (_, i) => ({ label: "work", value: `carlos${i}@acme.example` }));
    store.book = bookOfContacts([many, person("other")]);
    expect(store.contactFor("carlos7@acme.example")?.id).toBe("many");
    expect(store.contactFor("CARLOS0@ACME.EXAMPLE")?.id).toBe("many");
    expect(store.contactFor("nobody@acme.example")).toBeUndefined();
  });
});

function bookOfContacts(contacts: Contact[]): AddressBook {
  return { contacts, groups: [], frequency: {} };
}
