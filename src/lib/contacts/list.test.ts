import { describe, expect, it } from "vitest";
import type { Contact, Frequency } from "../ipc-types.generated";
import { highlightSegments, letterOf, listSections, recentFrom, sentTo } from "./list";

function person(id: string, displayName: string, email = `${id}@x.example`): Contact {
  return {
    id, uid: `u-${id}`, displayName, given: null, family: null, emails: [{ label: "work", value: email }], phones: [], org: null, title: null,
    notes: null, hasPhoto: false, groups: [], source: { kind: "local" }, etag: null, readOnly: false, favorite: false, updated: "2026-12-01T00:00:00Z",
  };
}

describe("letterOf", () => {
  it("folds accents so Núñez sits under N and Émile under E", () => {
    expect(letterOf("Núñez Pablo")).toBe("N");
    expect(letterOf("Émile Zola")).toBe("E");
  });

  it("puts digits, symbols and empty names under #", () => {
    expect(letterOf("1Password")).toBe("#");
    expect(letterOf("")).toBe("#");
  });
});

describe("listSections", () => {
  const book = [person("a", "Ana García"), person("b", "Álvaro Díaz"), person("n", "Núñez Pablo"), person("z", "Zoe Lund"), person("9", "4you")];

  it("sorts letters with accents folded and puts # last", () => {
    const sections = listSections(book, { favorites: [], frequency: {} });
    expect(sections.map((section) => section.key)).toEqual(["A", "N", "Z", "#"]);
    expect(sections[0].rows.map((r) => r.displayName)).toEqual(["Álvaro Díaz", "Ana García"]);
  });

  it("shows favourites first, by name, and lists each favourite under its letter too", () => {
    const sections = listSections(book, { favorites: ["n", "z"], frequency: {} });
    expect(sections[0]).toMatchObject({ key: "favorites", kind: "favorites" });
    expect(sections[0].rows.map((r) => r.id)).toEqual(["n", "z"]);
    const under = (key: string) => sections.find((section) => section.key === key)?.rows.map((r) => r.id);
    expect(under("N")).toEqual(["n"]);
    expect(under("Z")).toEqual(["z"]);
    expect(sections.map((section) => section.key)).toEqual(["favorites", "A", "N", "Z", "#"]);
  });

  it("lists a frequent person under its letter as well as in Frequent", () => {
    const frequency: Record<string, Frequency> = { "a@x.example": { sent: 2, last: "" } };
    const sections = listSections(book, { favorites: [], frequency });
    expect(sections[0]).toMatchObject({ key: "frequent", kind: "frequent" });
    expect(sections[0].rows.map((r) => r.id)).toEqual(["a"]);
    expect(sections.find((section) => section.key === "A")?.rows.map((r) => r.id)).toEqual(["b", "a"]);
  });

  it("builds Frequent from the book's send counts, most written first, after favourites", () => {
    const frequency: Record<string, Frequency> = {
      "a@x.example": { sent: 3, last: "2026-12-01T00:00:00Z" },
      "z@x.example": { sent: 9, last: "2026-12-01T00:00:00Z" },
    };
    const sections = listSections(book, { favorites: ["n"], frequency });
    expect(sections.map((section) => section.key)).toEqual(["favorites", "frequent", "A", "N", "Z", "#"]);
    expect(sections[1].rows.map((r) => r.id)).toEqual(["z", "a"]);
  });

  it("leaves Frequent out when nobody has been written to", () => {
    expect(listSections(book, { favorites: [], frequency: {} }).some((section) => section.kind === "frequent")).toBe(false);
  });

  it("counts the highest send count among a person's addresses", () => {
    const multi = person("m", "Mía", "mia@x.example");
    multi.emails.push({ label: "home", value: "mia@home.example" });
    expect(sentTo(multi, { "mia@x.example": { sent: 1, last: "" }, "mia@home.example": { sent: 4, last: "" } })).toBe(4);
  });
});

describe("highlightSegments", () => {
  it("marks the match, case- and accent-insensitively, and keeps the text as it was", () => {
    const text = "Carlos Méndez";
    const parts = highlightSegments(text, "mendez");
    expect(parts.filter((p) => p.hit).map((p) => p.text)).toEqual(["Méndez"]);
    expect(parts.map((p) => p.text).join("")).toBe(text);
  });

  it("marks every occurrence", () => {
    const parts = highlightSegments("Carrasco, Car", "car");
    expect(parts.filter((p) => p.hit).map((p) => p.text)).toEqual(["Car", "Car"]);
    expect(parts.map((p) => p.text).join("")).toBe("Carrasco, Car");
  });

  it("returns the text whole when there is no query or no match", () => {
    expect(highlightSegments("Ana", "")).toEqual([{ text: "Ana", hit: false }]);
    expect(highlightSegments("Ana", "zz")).toEqual([{ text: "Ana", hit: false }]);
  });

  it("maps matches back through accented letters", () => {
    const parts = highlightSegments("Ñandú", "andu");
    expect(parts.filter((p) => p.hit).map((p) => p.text)).toEqual(["andú"]);
  });
});

describe("recentFrom", () => {
  const rows = [
    { id: "1", subject: "Old", from: [{ name: "Ana", email: "ana@acme.example" }], date: "2026-11-01T10:00:00Z" },
    { id: "2", subject: "New", from: [{ name: "Ana", email: "ANA@acme.example" }], date: "2026-12-02T10:00:00Z" },
    { id: "3", subject: "Other", from: [{ name: "Bo", email: "bo@x.example" }], date: "2026-12-03T10:00:00Z" },
    { id: "4", subject: "Mid", from: [{ name: "Ana", email: "ana@acme.example" }], date: "2026-11-20T10:00:00Z" },
    { id: "5", subject: "Oldest", from: [{ name: "Ana", email: "ana@acme.example" }], date: "2026-10-01T10:00:00Z" },
  ];

  it("keeps only messages from the address, newest first, at most three", () => {
    expect(recentFrom(rows, "ana@acme.example").map((r) => r.id)).toEqual(["2", "4", "1"]);
  });

  it("is empty for a blank address", () => {
    expect(recentFrom(rows, "  ")).toEqual([]);
  });
});
