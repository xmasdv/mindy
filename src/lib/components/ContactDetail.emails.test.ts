// @vitest-environment happy-dom
import { cleanup, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { sendContactsAction } from "#lib/contacts/window-bridge";
import type { Contact } from "#lib/ipc-types.generated";
import { contacts } from "#lib/stores/contacts.svelte";
import ContactDetail from "./ContactDetail.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
// The contacts window hands "write" to the main window: the test only checks which address is handed over.
vi.mock("#lib/contacts/window-bridge", () => ({
  sendContactsAction: vi.fn(),
  onContactsAction: () => () => {},
  CONTACTS_ACTION_EVENT: "contacts:action",
}));

const LABELS = ["work", "home", "other"];
function person(count: number): Contact {
  return {
    id: "p1", uid: "u-p1", displayName: "Carlos Méndez", given: null, family: null,
    emails: Array.from({ length: count }, (_, i) => ({ label: LABELS[i % 3], value: `carlos${i}@acme.example` })),
    phones: [], org: null, title: null, notes: null, hasPhoto: false, groups: [], source: { kind: "local" }, etag: null,
    readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z",
  };
}

const sent = () => vi.mocked(sendContactsAction).mock.calls.map(([action]) => action);

beforeEach(() => {
  vi.mocked(sendContactsAction).mockClear();
  contacts.settings = { addOnReply: false, countRecipients: true, defaultCountry: "AR" };
});
afterEach(() => cleanup());

describe("ContactDetail with many addresses", () => {
  it("Write uses the principal address (the first one)", async () => {
    const user = userEvent.setup();
    const contact = person(10);
    render(ContactDetail, { props: { address: { name: contact.displayName, email: "carlos0@acme.example" }, contact, recent: [], remote: true } });
    await user.click(screen.getByRole("button", { name: "Write" }));
    expect(sent()).toEqual([{ kind: "write", address: { name: "Carlos Méndez", email: "carlos0@acme.example" } }]);
  });

  it("the ▾ next to Write lists every address and writes to the one picked", async () => {
    const user = userEvent.setup();
    const contact = person(10);
    render(ContactDetail, { props: { address: { name: contact.displayName, email: "carlos0@acme.example" }, contact, recent: [], remote: true } });
    await user.click(screen.getByRole("button", { name: "Choose the address to write to" }));
    const items = screen.getAllByRole("menuitem");
    expect(items).toHaveLength(10);
    await user.click(items[3]);
    expect(sent()).toEqual([{ kind: "write", address: { name: "Carlos Méndez", email: "carlos3@acme.example" } }]);
  });

  it("every address in the detail has its own Write to this address action", async () => {
    const user = userEvent.setup();
    const contact = person(10);
    const { container } = render(ContactDetail, { props: { address: { name: contact.displayName, email: "carlos0@acme.example" }, contact, recent: [], remote: true } });
    expect(screen.getAllByRole("button", { name: /^Write to carlos\d@acme\.example$/ })).toHaveLength(10);
    expect(container.querySelectorAll("button[aria-label^='Copy']")).toHaveLength(10);
    await user.click(screen.getByRole("button", { name: "Write to carlos6@acme.example" }));
    expect(sent()).toEqual([{ kind: "write", address: { name: "Carlos Méndez", email: "carlos6@acme.example" } }]);
  });

  it("marks the principal address in the list", () => {
    const contact = person(3);
    const { container } = render(ContactDetail, { props: { address: { name: contact.displayName, email: "carlos0@acme.example" }, contact, recent: [], remote: true } });
    const fields = [...container.querySelectorAll(".field")];
    expect(within(fields[0] as HTMLElement).getByText("Principal")).toBeTruthy();
    expect(within(fields[1] as HTMLElement).queryByText("Principal")).toBeNull();
  });

  it("a person with one address has neither the ▾ nor a principal badge", () => {
    const contact = person(1);
    render(ContactDetail, { props: { address: { name: contact.displayName, email: "carlos0@acme.example" }, contact, recent: [], remote: true } });
    expect(screen.queryByRole("button", { name: "Choose the address to write to" })).toBeNull();
    expect(screen.queryByText("Principal")).toBeNull();
  });
});
