import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import type { AddressBook, Contact } from "../ipc-types.generated";
import { ContactsStore } from "./contacts.svelte";

const EMPTY: AddressBook = { contacts: [], groups: [], frequency: {} };
const contact: Contact = {
  id: "c1", uid: "u1", displayName: "Ana", given: null, family: null, emails: [{ label: "work", value: "Ana@Acme.example" }], phones: [],
  org: null, title: null, notes: null, hasPhoto: true, groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z",
};

afterEach(() => vi.restoreAllMocks());

describe("ContactsStore", () => {
  it("loads the book once and keeps the first answer until it changes", async () => {
    const load = vi.spyOn(api, "loadAddressBook").mockResolvedValue({ ...EMPTY, contacts: [contact] });
    const store = new ContactsStore();
    await Promise.all([store.ensureLoaded(), store.ensureLoaded()]);
    await store.ensureLoaded();
    expect(load).toHaveBeenCalledTimes(1);
    expect(store.book.contacts).toHaveLength(1);
    expect(store.contactFor("ana@acme.example")?.id).toBe("c1");
  });

  it("keeps an unreadable book as a failure with its detail, and changes nothing", async () => {
    vi.spyOn(api, "loadAddressBook").mockRejectedValue({ kind: "storage", detail: "unreadable", message: "x" });
    const store = new ContactsStore();
    await store.ensureLoaded();
    expect(store.loaded).toBe(true);
    expect(store.failure?.detail).toBe("unreadable");
    expect(store.book.contacts).toEqual([]);
  });

  it("refreshes the book after a save and returns the saved contact", async () => {
    const load = vi.spyOn(api, "loadAddressBook").mockResolvedValue({ ...EMPTY, contacts: [contact] });
    vi.spyOn(api, "saveContact").mockResolvedValue(contact);
    const store = new ContactsStore();
    const saved = await store.save(contact, null);
    expect(saved.id).toBe("c1");
    expect(load).toHaveBeenCalledTimes(1);
    expect(store.book.contacts[0].displayName).toBe("Ana");
  });

  it("fetches a photo once per contact and forgets it after the book is erased", async () => {
    const photo = vi.spyOn(api, "getContactPhoto").mockResolvedValue("data:image/jpeg;base64,AAAA");
    vi.spyOn(api, "eraseContacts").mockResolvedValue(null);
    vi.spyOn(api, "loadAddressBook").mockResolvedValue(EMPTY);
    const store = new ContactsStore();
    store.book = { ...EMPTY, contacts: [contact] };
    await store.photoForEmail("ANA@acme.example");
    await store.photoFor("c1");
    expect(photo).toHaveBeenCalledTimes(1);
    await store.erase();
    await store.photoFor("c1");
    expect(photo).toHaveBeenCalledTimes(2);
  });

  it("resolves an address to the saved contact's display name (case-insensitively) and falls back when absent or blank", () => {
    const store = new ContactsStore();
    store.book = {
      ...EMPTY,
      contacts: [
        { ...contact, id: "l1", displayName: "Lucas San Miguel", emails: [{ label: "work", value: "lucas@ddv.com.ar" }] },
        { ...contact, id: "b1", displayName: "   ", emails: [{ label: "work", value: "blank@example.com" }] },
      ],
    };
    expect(store.resolveAddress({ name: null, email: "LUCAS@ddv.com.ar" })).toEqual({
      name: "Lucas San Miguel",
      email: "LUCAS@ddv.com.ar",
    });
    expect(store.resolveAddress({ name: "Old Header Name", email: "lucas@ddv.com.ar" })).toEqual({
      name: "Lucas San Miguel",
      email: "lucas@ddv.com.ar",
    });
    expect(store.resolveAddress({ name: "Keep Me", email: "blank@example.com" })).toEqual({
      name: "Keep Me",
      email: "blank@example.com",
    });
    expect(store.resolveAddress({ name: null, email: "unknown@example.com" })).toEqual({
      name: null,
      email: "unknown@example.com",
    });
  });
});
