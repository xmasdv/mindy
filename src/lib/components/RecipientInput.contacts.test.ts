// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import type { AddressBook, Contact, Group } from "#lib/ipc-types.generated";
import { contacts } from "#lib/stores/contacts.svelte";
import RecipientInput from "./RecipientInput.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

function contact(id: string, name: string, email: string): Contact {
  return {
    id, uid: `u-${id}`, displayName: name, given: null, family: null, emails: [{ label: "work", value: email }], phones: [], org: null, title: null,
    notes: null, hasPhoto: false, groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z",
  };
}

function book(members: number): AddressBook {
  const contacts = Array.from({ length: members }, (_, i) => contact(`m${i}`, `Miembro ${i}`, `m${i}@team.example`));
  const group: Group = { id: "g", name: "Equipo", members: contacts.map((c) => c.id) };
  return { contacts, groups: [group], frequency: {} };
}

function useBook(value: AddressBook) {
  contacts.book = value;
  contacts.loaded = true;
  contacts.failure = null;
  vi.spyOn(api, "loadAddressBook").mockResolvedValue(value);
}

beforeEach(() => {
  vi.restoreAllMocks();
});
afterEach(() => {
  cleanup();
  useBook({ contacts: [], groups: [], frequency: {} });
});

describe("RecipientInput with the address book", () => {
  it("a group row inserts every member", async () => {
    useBook(book(2));
    const user = userEvent.setup();
    render(RecipientInput, { label: "To", id: "to", value: "equ", accountId: "a", memory: {} });
    const input = screen.getByRole("combobox", { name: "To" }) as HTMLInputElement;
    await user.click(input);
    await user.click(await screen.findByRole("option", { name: /Equipo/ }));
    expect(input.value).toContain("m0@team.example");
    expect(input.value).toContain("m1@team.example");
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("a group over 50 members asks before inserting them", async () => {
    useBook(book(51));
    const user = userEvent.setup();
    render(RecipientInput, { label: "To", id: "to", value: "equ", accountId: "a", memory: {} });
    const input = screen.getByRole("combobox", { name: "To" }) as HTMLInputElement;
    await user.click(input);
    await user.click(await screen.findByRole("option", { name: /Equipo/ }));
    const dialog = await screen.findByRole("alertdialog", { name: "Add Equipo?" });
    expect(dialog.textContent).toContain("51 contacts");
    expect(input.value).toBe("equ");
    await user.click(screen.getByRole("button", { name: "Add all" }));
    expect(input.value).toContain("m50@team.example");
  });
});
