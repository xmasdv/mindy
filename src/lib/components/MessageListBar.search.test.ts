// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defaultOptions } from "#lib/search-all";
import { mail } from "#lib/store.svelte";
import { contacts } from "#lib/stores/contacts.svelte";
import { live, resetStore } from "#lib/test-support";
import type { Contact } from "#lib/ipc-types.generated";
import MessageListBar from "./MessageListBar.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

function person(id: string, displayName: string, email: string): Contact {
  return {
    id, uid: `u-${id}`, displayName, given: null, family: null, emails: [{ label: "work", value: email }], phones: [], org: null, title: null,
    notes: null, hasPhoto: false, groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z",
  };
}

function renderBar() {
  return render(MessageListBar, {
    props: { query: "", options: defaultOptions(), filtersOpen: false, onsearch: () => {}, onreset: () => {}, onscope: () => {}, onclear: () => {} },
  });
}

/** Types into the main search field and focuses it, as a user does. */
async function typeInSearch(text: string) {
  const input = screen.getByRole("searchbox") as HTMLInputElement;
  await fireEvent.focus(input);
  await fireEvent.input(input, { target: { value: text } });
  return input;
}

beforeEach(() => {
  resetStore(mail);
  mail.accounts.items = [{ id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as never];
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.list.messages = [live("a", "INBOX", 1, 1, { subject: "Carlos: presupuesto", from: [{ name: "Carlos Méndez", email: "carlos@acme.example" }] })];
  contacts.book = {
    contacts: [person("1", "Carlos Méndez", "carlos@acme.example"), person("2", "Carla Núñez", "carla@estudio.example")],
    groups: [],
    frequency: {},
  };
  contacts.loaded = true;
  contacts.failure = null;
});

afterEach(() => {
  cleanup();
  contacts.book = { contacts: [], groups: [], frequency: {} };
  contacts.closeCard();
});

describe("the main search while typing", () => {
  it("shows a Contacts section above the messages, accent-insensitive", async () => {
    renderBar();
    await typeInSearch("carlos");
    const contactsGroup = screen.getByRole("group", { name: "Contacts" });
    const messagesGroup = screen.getByRole("group", { name: "Messages" });
    // The contacts section comes first in the DOM, so it is above the messages.
    expect(contactsGroup.compareDocumentPosition(messagesGroup) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(contactsGroup).getByRole("button", { name: /Carlos Méndez/ })).toBeTruthy();
    expect(within(messagesGroup).getByRole("button", { name: /presupuesto/ })).toBeTruthy();
  });

  it("finds an accented name with a plain query", async () => {
    renderBar();
    await typeInSearch("nunez");
    expect(screen.getByRole("button", { name: /Carla Núñez/ })).toBeTruthy();
  });

  it("shows at most five contacts", async () => {
    contacts.book = { ...contacts.book, contacts: Array.from({ length: 8 }, (_, i) => person(`${i}`, `Ana ${i}`, `ana${i}@x.example`)) };
    renderBar();
    await typeInSearch("ana");
    // "See all" is also a button in the group; only the person rows count here.
    const rows = within(screen.getByRole("group", { name: "Contacts" })).getAllByRole("button").filter((b) => b.classList.contains("person"));
    expect(rows).toHaveLength(5);
  });

  it("moves the highlight with the arrows and opens the highlighted contact with Enter", async () => {
    renderBar();
    await typeInSearch("carla");
    const input = screen.getByRole("searchbox");
    await fireEvent.keyDown(input, { key: "ArrowDown" });
    expect(screen.getByRole("button", { name: /Carla Núñez/ }).classList.contains("active")).toBe(true);
    await fireEvent.keyDown(input, { key: "Enter" });
    expect(contacts.card).toMatchObject({ address: { email: "carla@estudio.example" }, keyboard: true });
  });

  it("opens the floating card of a contact that is clicked", async () => {
    renderBar();
    await typeInSearch("carla");
    await fireEvent.click(screen.getByRole("button", { name: /Carla Núñez/ }));
    expect(contacts.card?.address).toEqual({ name: "Carla Núñez", email: "carla@estudio.example" });
  });

  it("shows nothing while the field is empty or not focused", async () => {
    renderBar();
    const input = screen.getByRole("searchbox") as HTMLInputElement;
    await fireEvent.input(input, { target: { value: "carlos" } });
    expect(screen.queryByRole("group", { name: "Contacts" })).toBeNull();
  });
});
