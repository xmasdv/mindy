// The browser-preview address book follows the backend's rules (contacts/model.rs, contacts/store.rs,
// commands/contacts.rs): refused input leaves the book unchanged, a group member must be a contact, and
// switching the recipient count off clears the counts.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AddressBook, Contact, ContactSettings } from "./ipc-types.generated";
import { mockInvoke } from "./mock";

type Args = Record<string, unknown>;

/** Runs one command with its timers advanced; resolves to the outcome instead of rejecting. */
async function attempt(command: string, args: Args = {}): Promise<{ ok: true; value: unknown } | { ok: false; error: unknown }> {
  const settled = mockInvoke(command, args).then(
    (value) => ({ ok: true as const, value }),
    (error: unknown) => ({ ok: false as const, error }),
  );
  await vi.runAllTimersAsync();
  return settled;
}

async function call<T>(command: string, args: Args = {}): Promise<T> {
  const outcome = await attempt(command, args);
  if (!outcome.ok) throw outcome.error;
  return outcome.value as T;
}

function draft(email: string, name = email): Contact {
  return {
    id: "",
    uid: "",
    displayName: name,
    given: null,
    family: null,
    emails: [{ label: "work", value: email }],
    phones: [],
    org: null,
    title: null,
    notes: null,
    hasPhoto: false,
    groups: [],
    source: { kind: "local" },
    etag: null,
    readOnly: false, favorite: false,
    updated: new Date().toISOString(),
  };
}

describe("address book (browser preview)", () => {
  beforeEach(async () => {
    vi.useFakeTimers();
    await call("erase_contacts");
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("saves a contact with an id and a uid, and lists it without photo bytes", async () => {
    const saved = await call<Contact>("save_contact", { contact: draft("ana@example.com", "Ana"), photo: null });
    expect(saved.id).toMatch(/^[0-9a-f-]{36}$/);
    expect(saved.uid).not.toBe("");
    const book = await call<AddressBook>("load_address_book");
    expect(book.contacts.map((c) => c.displayName)).toEqual(["Ana"]);
    expect(book.contacts[0]).not.toHaveProperty("photo");
  });

  it("refuses an invalid address and leaves the book unchanged", async () => {
    await call("save_contact", { contact: draft("ana@example.com"), photo: null });
    const outcome = await attempt("save_contact", { contact: draft("not-an-email"), photo: null });
    expect(outcome.ok).toBe(false);
    expect((await call<AddressBook>("load_address_book")).contacts).toHaveLength(1);
  });

  it("refuses a group member that is not in the book, and keeps memberships in step on delete", async () => {
    const ana = await call<Contact>("save_contact", { contact: draft("ana@example.com", "Ana"), photo: null });
    const ghost = await attempt("save_group", { group: { id: "", name: "Ghosts", members: [crypto.randomUUID()] } });
    expect(ghost.ok).toBe(false);
    const team = await call<{ id: string }>("save_group", { group: { id: "", name: "Team", members: [ana.id] } });
    let book = await call<AddressBook>("load_address_book");
    expect(book.contacts[0].groups).toEqual([team.id]);
    await call("delete_contacts", { ids: [ana.id] });
    book = await call<AddressBook>("load_address_book");
    expect(book.contacts).toEqual([]);
    expect(book.groups[0].members).toEqual([]);
  });

  it("uploads, returns and removes a photo; a malformed upload is refused", async () => {
    const ana = await call<Contact>("save_contact", {
      contact: draft("ana@example.com", "Ana"),
      photo: { kind: "upload", dataBase64: btoa("pixels") },
    });
    expect(ana.hasPhoto).toBe(true);
    expect(await call<string | null>("get_contact_photo", { id: ana.id })).toMatch(/^data:image\//);
    const bad = await attempt("save_contact", { contact: draft("bo@example.com", "Bo"), photo: { kind: "upload", dataBase64: "!!!" } });
    expect(bad.ok).toBe(false);
    const removed = await call<Contact>("save_contact", { contact: { ...ana }, photo: { kind: "remove" } });
    expect(removed.hasPhoto).toBe(false);
    expect(await call<string | null>("get_contact_photo", { id: ana.id })).toBeNull();
  });

  it("counts each address once per message, and switching the count off clears the counts", async () => {
    await call("record_sent", { addresses: ["ana@example.com", "ANA@example.com", "bo@example.com"] });
    expect((await call<AddressBook>("load_address_book")).frequency["ana@example.com"].sent).toBe(1);
    const settings = await call<ContactSettings>("get_contact_settings");
    expect(settings).toEqual({ addOnReply: false, countRecipients: true, defaultCountry: "AR" });
    await call("set_contact_settings", { settings: { addOnReply: true, countRecipients: false, defaultCountry: "AR" } });
    expect((await call<AddressBook>("load_address_book")).frequency).toEqual({});
    await call("record_sent", { addresses: ["bo@example.com"] });
    expect((await call<AddressBook>("load_address_book")).frequency).toEqual({});
    expect(await call<ContactSettings>("get_contact_settings")).toEqual({ addOnReply: true, countRecipients: false, defaultCountry: "AR" });
  });

  it("answers the export without a file (no native dialog in the preview) and erases the book", async () => {
    await call("save_contact", { contact: draft("ana@example.com", "Ana"), photo: null });
    expect(await call("export_contacts", { ids: null, version: "4.0" })).toBeNull();
    await call("erase_contacts");
    expect((await call<AddressBook>("load_address_book")).contacts).toEqual([]);
  });
});
