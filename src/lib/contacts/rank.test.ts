import { describe, expect, it } from "vitest";
import type { AddressBook, Contact, Group } from "../ipc-types.generated";
import { contactMatches, findNameMatches, fold, groupAddresses, initialsOf, matchedAddress, rankRecipients, searchContacts } from "./rank";

function contact(id: string, displayName: string, extra: Partial<Contact> = {}): Contact {
  return {
    id, uid: `uid-${id}`, displayName, given: null, family: null, emails: [], phones: [], org: null, title: null,
    notes: null, hasPhoto: false, groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z",
    ...extra,
  };
}

const ana = contact("1", "Ana García", { emails: [{ label: "work", value: "ana@acme.example" }], org: "ACME S.A.", phones: [{ label: "mobile", value: "+54 11 4555-0101" }] });
const susana = contact("2", "Susana Ruiz", { emails: [{ label: "home", value: "susana@mail.example" }] });
const nunez = contact("3", "Núñez Pablo", { emails: [{ label: "work", value: "pablo@nunez.example" }], notes: "secreto de sala" });
const grace = contact("4", "Grace Hopper", { emails: [{ label: "work", value: "grace@navy.example" }] });
const book = (contacts: Contact[], groups: Group[] = [], frequency: AddressBook["frequency"] = {}): AddressBook => ({ contacts, groups, frequency });

describe("fold", () => {
  it("lowercases and drops accents", () => {
    expect(fold("Núñez ÁLVARO")).toBe("nunez alvaro");
  });
});

describe("searchContacts", () => {
  const all = [susana, nunez, ana, grace];

  it("finds a contact by name, any address, organisation or phone, ignoring case and accents", () => {
    expect(searchContacts(all, "ana").map((c) => c.displayName)).toEqual(["Ana García", "Susana Ruiz"]);
    expect(searchContacts(all, "PABLO@NUNEZ").map((c) => c.id)).toEqual(["3"]);
    expect(searchContacts(all, "nunez").map((c) => c.id)).toEqual(["3"]);
    expect(searchContacts(all, "núñez").map((c) => c.id)).toEqual(["3"]);
    expect(searchContacts(all, "acme").map((c) => c.id)).toEqual(["1"]);
    expect(searchContacts(all, "4555-0101").map((c) => c.id)).toEqual(["1"]);
    expect(searchContacts(all, "navy.example").map((c) => c.id)).toEqual(["4"]);
  });

  it("does not search notes", () => {
    expect(contactMatches(nunez, "secreto")).toBe(false);
  });

  it("lists every contact by name when the query is empty", () => {
    expect(searchContacts(all, "  ").map((c) => c.displayName)).toEqual(["Ana García", "Grace Hopper", "Núñez Pablo", "Susana Ruiz"]);
  });

  it("puts names that start with the query first", () => {
    const sofia = contact("5", "Sofía Ana Torres");
    expect(searchContacts([sofia, susana, ana], "ana").map((c) => c.id)).toEqual(["1", "5", "2"]);
  });
});

describe("rankRecipients", () => {
  const frequent = contact("10", "Ana Pérez", { emails: [{ label: "work", value: "ana@x.example" }] });
  const other = contact("11", "Anabel Ruiz", { emails: [{ label: "work", value: "anabel@x.example" }] });
  const team: Group = { id: "g1", name: "Ana's team", members: ["10", "11"] };

  it("ranks book addresses before session recents, with the group after the contacts", () => {
    const result = rankRecipients(
      book([other, frequent], [team], { "ana@x.example": { sent: 3, last: "2026-12-10T00:00:00Z" } }),
      "ana",
      [{ name: "Ana Old", email: "ana.old@elsewhere.example" }],
    );
    expect(result.map((s) => (s.kind === "group" ? `group:${s.group.name}` : s.address.email))).toEqual([
      "ana@x.example",
      "anabel@x.example",
      "group:Ana's team",
      "ana.old@elsewhere.example",
    ]);
  });

  it("gives a group its members as recipients, and skips a member without an address", () => {
    const noMail = contact("12", "Sin correo");
    const group: Group = { id: "g2", name: "Equipo", members: ["10", "12"] };
    expect(groupAddresses(book([frequent, noMail], [group]), group)).toEqual([{ name: "Ana Pérez", email: "ana@x.example" }]);
  });

  it("shows an address once, from the book rather than the session", () => {
    const result = rankRecipients(book([frequent]), "ana@x", [{ name: "Ana Recent", email: "ANA@x.example" }]);
    expect(result).toHaveLength(1);
    expect(result[0].kind).toBe("contact");
  });

  it("returns nothing for an empty fragment", () => {
    expect(rankRecipients(book([frequent]), "  ", [])).toEqual([]);
  });
});

describe("initialsOf", () => {
  it("uses the first and last word, or one letter, or the fallback", () => {
    expect(initialsOf("ana maría García", "x")).toBe("AG");
    expect(initialsOf("grace", "x")).toBe("G");
    expect(initialsOf("", "bea@x.example")).toBe("B");
  });
});

/** A person with ten addresses (the owner's case): carlos0 is the principal one, the rest are secondary. */
function manyMails(): Contact {
  const labels = ["work", "home", "other"];
  return contact("many", "Carlos Méndez", {
    emails: Array.from({ length: 10 }, (_, i) => ({ label: labels[i % 3], value: `carlos${i}@acme.example` })),
  });
}

describe("people with many addresses", () => {
  it("finds the person by any of their ten addresses", () => {
    const book = [contact("other", "Ana"), manyMails()];
    expect(searchContacts(book, "carlos7@acme.example").map((c) => c.id)).toEqual(["many"]);
    expect(searchContacts(book, "CARLOS9").map((c) => c.id)).toEqual(["many"]);
  });

  it("shows the matched address when only a secondary one matches, the principal one otherwise", () => {
    const person = manyMails();
    expect(matchedAddress(person, "carlos7")).toEqual({ name: "Carlos Méndez", email: "carlos7@acme.example" });
    expect(matchedAddress(person, "carlos0")).toEqual({ name: "Carlos Méndez", email: "carlos0@acme.example" });
    expect(matchedAddress(person, "méndez")).toEqual({ name: "Carlos Méndez", email: "carlos0@acme.example" });
    expect(matchedAddress(person, "")).toEqual({ name: "Carlos Méndez", email: "carlos0@acme.example" });
  });

  it("suggests only the address that matched, not all ten", () => {
    const book: AddressBook = { contacts: [manyMails()], groups: [], frequency: {} };
    const suggestions = rankRecipients(book, "carlos7", []);
    expect(suggestions).toEqual([{ kind: "contact", address: { name: "Carlos Méndez", email: "carlos7@acme.example" } }]);
  });

  it("suggests every address when the name is typed", () => {
    const book: AddressBook = { contacts: [manyMails()], groups: [], frequency: {} };
    expect(rankRecipients(book, "méndez", [])).toHaveLength(10);
  });
});

describe("findNameMatches", () => {
  it("matches by normalized full name (case, accents, comma-reversed, and given+family)", () => {
    const liliana = contact("l1", "Liliana Sánchez", { emails: [{ label: "personal", value: "lili@gmail.example" }] });
    const split = contact("l2", "J. Pérez", { given: "Juan", family: "Pérez", emails: [{ label: "work", value: "jp@x.example" }] });
    const book = [liliana, split];
    expect(findNameMatches(book, "Liliana Sanchez").map((c) => c.id)).toEqual(["l1"]);
    expect(findNameMatches(book, "Sanchez, Liliana").map((c) => c.id)).toEqual(["l1"]);
    expect(findNameMatches(book, "Juan Perez").map((c) => c.id)).toEqual(["l2"]);
  });

  it("ignores single-word, email-like, and generic sender names to avoid false positives", () => {
    const book = [
      contact("c1", "Info"),
      contact("c2", "Carlos"),
      contact("c3", "No Reply"),
      contact("c4", "Atención al Cliente"),
    ];
    expect(findNameMatches(book, "Info")).toEqual([]);
    expect(findNameMatches(book, "Carlos")).toEqual([]);
    expect(findNameMatches(book, "No Reply")).toEqual([]);
    expect(findNameMatches(book, "Atencion al Cliente")).toEqual([]);
    expect(findNameMatches(book, "liliana@dvdistribuidora.com.ar")).toEqual([]);
    expect(findNameMatches(book, "")).toEqual([]);
  });
});

