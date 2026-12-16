// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import contactsCaps from "../../../src-tauri/capabilities/contacts.json";
import layoutSource from "../+layout.svelte?raw";
import { api } from "#lib/api";
import type { AddressBook, Contact } from "#lib/ipc-types.generated";
import { contacts } from "#lib/stores/contacts.svelte";
import Page from "./+page.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const ana: Contact = {
  id: "11111111-1111-4111-8111-111111111111", uid: "u-1", displayName: "Ana García", given: null, family: null,
  emails: [{ label: "work", value: "ana@acme.example" }], phones: [], org: null, title: null, notes: null, hasPhoto: false,
  groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z",
};
const BOOK: AddressBook = { contacts: [ana], groups: [], frequency: {} };

beforeEach(() => {
  contacts.book = BOOK;
  contacts.loaded = true;
  contacts.failure = null;
  vi.spyOn(api, "loadAddressBook").mockResolvedValue(BOOK);
  vi.spyOn(api, "getContactSettings").mockResolvedValue({ addOnReply: false, countRecipients: true, defaultCountry: "AR" });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  contacts.book = { contacts: [], groups: [], frequency: {} };
});

describe("the contacts window route", () => {
  it("renders the search, the list and the selected person on the same screen", () => {
    render(Page);
    expect(screen.getByRole("combobox", { name: "Search contacts" })).toBeTruthy();
    expect(screen.getByRole("listbox", { name: "Contacts" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Ana García" })).toBeTruthy();
  });

  it("grants window destroy capability so onCloseRequested can close the contacts window", () => {
    expect(contactsCaps.permissions).toContain("core:window:allow-destroy");
  });

  it("guards updater startup in +layout.svelte away from /contacts", () => {
    expect(layoutSource).toContain('!window.location.pathname.startsWith("/contacts")');
  });
});
