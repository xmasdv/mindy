import { describe, expect, it } from "vitest";
import { accountColor, avatarColor, hashString, initials } from "./avatar";

describe("initials", () => {
  it("uses first and last word of the name", () => {
    expect(initials({ name: "Grace Brewster Hopper", email: "g@x.example" })).toBe("GH");
    expect(initials({ name: "Linus", email: "l@x.example" })).toBe("L");
  });
  it("falls back to the address local part", () => {
    expect(initials({ name: null, email: "ana.perez@x.example" })).toBe("AP");
    expect(initials({ name: "  ", email: "notifications@github.example" })).toBe("N");
  });
  it("handles accents, quotes and missing addresses", () => {
    expect(initials({ name: '"álvaro núñez"', email: "a@x.example" })).toBe("ÁN");
    expect(initials(undefined)).toBe("?");
    expect(initials({ name: "", email: "" })).toBe("?");
    expect(initials({ name: "???", email: "" })).toBe("?");
  });
});

describe("colors", () => {
  it("are deterministic and case-insensitive", () => {
    expect(avatarColor("Ana@X.example")).toBe(avatarColor("ana@x.example"));
    expect(avatarColor("ana@x.example")).toBe(avatarColor("ana@x.example"));
    expect(hashString("a")).toBe(hashString("a"));
  });
  it("return palette hex colors and spread across addresses", () => {
    const colors = new Set(Array.from({ length: 60 }, (_, i) => avatarColor(`user${i}@x.example`)));
    for (const c of colors) expect(c).toMatch(/^#[0-9a-f]{6}$/);
    expect(colors.size).toBeGreaterThan(5);
  });
  it("account colors are stable per id", () => {
    expect(accountColor("demo-1")).toBe(accountColor("demo-1"));
    expect(accountColor("demo-1")).toMatch(/^#[0-9a-f]{6}$/);
  });
});
