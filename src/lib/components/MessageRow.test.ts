// @vitest-environment happy-dom
import { tick } from "svelte";
import { cleanup, render } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Contact } from "#lib/ipc-types.generated";
import { contacts } from "#lib/stores/contacts.svelte";
import { live } from "#lib/test-support";
import type { ListRow } from "#lib/types";
import MessageRow from "./MessageRow.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

function makeRow(overrides: Partial<ListRow> = {}): ListRow {
  return live("acc", "INBOX", 10, 1, {
    from: [{ name: null, email: "lucas@ddv.com.ar" }],
    to: [{ name: null, email: "me@example.com" }],
    subject: "Anulación de cobro duplicado",
    preview: "Buenas tardes",
    date: "2026-10-01T12:00:00Z",
    seen: true,
    ...overrides,
  });
}

function makeContact(id: string, displayName: string, email: string): Contact {
  return {
    id,
    uid: `u-${id}`,
    displayName,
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
    readOnly: false,
    favorite: false,
    updated: "2026-12-16T00:00:00Z",
  };
}

beforeEach(() => {
  contacts.book = { contacts: [], groups: [], frequency: {} };
  contacts.loaded = true;
});

afterEach(() => {
  cleanup();
  contacts.book = { contacts: [], groups: [], frequency: {} };
});

describe("MessageRow contact name resolution", () => {
  it("updates sender name and avatar initials live as soon as the address is saved in contacts", async () => {
    const { container } = render(MessageRow, {
      props: {
        message: makeRow(),
        rowIndex: 1,
        compact: false,
        showRecipients: false,
        selected: false,
        cursor: false,
        open: false,
        account: null,
        onpress: () => {},
        onchoose: () => {},
        oncontext: () => {},
        ontoggleflag: () => {},
      },
    });
    expect(container.querySelector(".from")?.textContent).toBe("lucas@ddv.com.ar");
    expect(container.querySelector(".avatar")?.textContent?.trim()).toBe("L");

    contacts.book = { contacts: [makeContact("l1", "Lucas San Miguel", "lucas@ddv.com.ar")], groups: [], frequency: {} };
    await tick();

    expect(container.querySelector(".from")?.textContent).toBe("Lucas San Miguel");
    expect(container.querySelector(".avatar")?.textContent?.trim()).toBe("LM");
  });

  it("prefers the saved contact name over the header name and resolves recipients in Sent", () => {
    contacts.book = { contacts: [makeContact("l1", "Lucas San Miguel", "lucas@ddv.com.ar")], groups: [], frequency: {} };
    const { container } = render(MessageRow, {
      props: {
        message: makeRow({
          from: [{ name: "Lucas Header", email: "lucas@ddv.com.ar" }],
          to: [{ name: null, email: "lucas@ddv.com.ar" }],
        }),
        rowIndex: 1,
        compact: false,
        showRecipients: true,
        selected: false,
        cursor: false,
        open: false,
        account: null,
        onpress: () => {},
        onchoose: () => {},
        oncontext: () => {},
        ontoggleflag: () => {},
      },
    });
    expect(container.querySelector(".from")?.textContent).toContain("Lucas San Miguel");
    expect(container.querySelector(".avatar")?.textContent?.trim()).toBe("LM");
  });
});
