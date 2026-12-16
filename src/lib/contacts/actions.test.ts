import { describe, expect, it } from "vitest";
import type { Contact } from "../ipc-types.generated";
import { cardActions, MEET_NEW, phoneEntries, teamsLinks } from "./actions";

function person(overrides: Partial<Contact> = {}): Contact {
  return {
    id: "11111111-1111-4111-8111-111111111111",
    uid: "uid-1",
    displayName: "Carlos Méndez",
    given: null,
    family: null,
    emails: [{ label: "work", value: "carlos@acme.example" }],
    phones: [],
    org: null,
    title: null,
    notes: null,
    hasPhoto: false,
    groups: [],
    source: { kind: "local" },
    etag: null,
    readOnly: false, favorite: false,
    updated: "2026-06-01T00:00:00Z",
    ...overrides,
  };
}

const address = { name: "Carlos Méndez", email: "carlos@acme.example" };
const kinds = (list: { kind: string }[]) => list.map((a) => a.kind);

describe("cardActions", () => {
  it("shows every action, in the owner's order, for a contact with phones and an address", () => {
    const actions = cardActions({
      address,
      contact: person({
        phones: [
          { label: "mobile", value: "011 15 4555-0101" },
          { label: "work", value: "11 4555-0102" },
        ],
      }),
      country: "AR",
    });
    expect(kinds(actions)).toEqual(["write", "call", "teams", "meet", "whatsapp", "searchMail"]);
  });

  it("gives Teams both the chat and the call link, by address", () => {
    const teams = cardActions({ address, contact: person(), country: "AR" }).find((a) => a.kind === "teams");
    expect(teams).toEqual({
      kind: "teams",
      chat: "https://teams.microsoft.com/l/chat/0/0?users=carlos%40acme.example",
      call: "https://teams.microsoft.com/l/call/0/0?users=carlos%40acme.example",
    });
    expect(teamsLinks("a+b@x.example").chat).toBe("https://teams.microsoft.com/l/chat/0/0?users=a%2Bb%40x.example");
  });

  it("opens Meet on the new-meeting page", () => {
    const meet = cardActions({ address, contact: person(), country: "AR" }).find((a) => a.kind === "meet");
    expect(meet).toEqual({ kind: "meet", href: MEET_NEW });
    expect(MEET_NEW).toBe("https://meet.google.com/new");
  });

  it("hides call and WhatsApp when there is no phone", () => {
    expect(kinds(cardActions({ address, contact: person(), country: "AR" }))).toEqual(["write", "teams", "meet", "searchMail"]);
  });

  it("offers WhatsApp only for phones that are numbers", () => {
    const actions = cardActions({
      address: null,
      contact: person({ phones: [{ label: "mobile", value: "no tengo" }, { label: "home", value: "+1 (415) 555-2671" }] }),
      country: "AR",
    });
    expect(kinds(actions)).toEqual(["call", "whatsapp"]);
    const whatsapp = actions.find((a) => a.kind === "whatsapp");
    expect(whatsapp).toEqual({
      kind: "whatsapp",
      phones: [{ label: "home", typed: "+1 (415) 555-2671", tel: "tel:+14155552671", whatsapp: "https://wa.me/14155552671" }],
    });
  });

  it("adds 'add to contacts' only for a person who is not in the book, and nothing without an address", () => {
    expect(kinds(cardActions({ address, contact: null, country: "AR" }))).toEqual(["write", "teams", "meet", "searchMail", "add"]);
    expect(cardActions({ address: null, contact: null, country: "AR" })).toEqual([]);
  });

  it("uses the default country for the phone links", () => {
    const entries = phoneEntries(person({ phones: [{ label: "mobile", value: "0612 345 678" }] }), "ES");
    expect(entries[0].tel).toBe("tel:+34612345678");
  });
});
