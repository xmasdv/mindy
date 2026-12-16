import { describe, expect, it } from "vitest";
import { addressOf, contactFor, sentAddresses, unknownRecipients } from "./add-on-reply";

describe("addressOf", () => {
  it("reads a bare address and a named one", () => {
    expect(addressOf("ana@example.com")).toEqual({ name: null, email: "ana@example.com" });
    expect(addressOf("Ana Lopez <ana@example.com>")).toEqual({ name: "Ana Lopez", email: "ana@example.com" });
  });

  it("unquotes a quoted name and drops an empty one", () => {
    expect(addressOf('"Lopez, Ana" <ana@example.com>').name).toBe("Lopez, Ana");
    expect(addressOf("<ana@example.com>").name).toBeNull();
  });
});

describe("sentAddresses", () => {
  it("takes To, Cc and Bcc once each, matched without case", () => {
    const out = sentAddresses(["Ana <ana@example.com>", "bo@example.com"], ["ANA@example.com"], ["bo@example.com", "cy@example.com"]);
    expect(out).toEqual(["ana@example.com", "bo@example.com", "cy@example.com"]);
  });

  it("is empty when nobody was written to", () => {
    expect(sentAddresses([], [], [])).toEqual([]);
  });
});

describe("unknownRecipients", () => {
  it("leaves out the people the book already has, and keeps the first name written", () => {
    const known = new Set(["known@example.com"]);
    const out = unknownRecipients(
      [
        { name: "Known", email: "known@example.com" },
        { name: "Bo", email: "bo@example.com" },
        { name: null, email: "BO@example.com" },
        { name: "Cy", email: "cy@example.com" },
      ],
      (email) => known.has(email.toLowerCase()),
    );
    expect(out).toEqual([
      { name: "Bo", email: "bo@example.com" },
      { name: "Cy", email: "cy@example.com" },
    ]);
  });

  it("is empty when every recipient is known", () => {
    expect(unknownRecipients([{ name: null, email: "a@example.com" }], () => true)).toEqual([]);
  });
});

describe("contactFor", () => {
  const now = new Date("2026-12-16T10:00:00Z");

  it("builds a local contact with the name, or the address when there is no name", () => {
    const named = contactFor({ name: "Ana Lopez", email: "ana@example.com" }, now);
    expect(named).toMatchObject({
      id: "",
      uid: "",
      displayName: "Ana Lopez",
      emails: [{ label: "other", value: "ana@example.com" }],
      source: { kind: "local" },
      readOnly: false,
      favorite: false,
      updated: "2026-12-16T10:00:00.000Z",
    });
    expect(contactFor({ name: "  ", email: "bo@example.com" }, now).displayName).toBe("bo@example.com");
  });
});
