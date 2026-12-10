import { describe, expect, it } from "vitest";
import { avatarHue, initials } from "./reader-avatar";

describe("reader avatar", () => {
  it("takes first and last name initials", () => {
    expect(initials({ name: "Ana María López", email: "a@x.com" })).toBe("AL");
  });
  it("uses two letters of a single word and the address when there is no name", () => {
    expect(initials({ name: "Mindy", email: "a@x.com" })).toBe("MI");
    expect(initials({ name: null, email: "juan.perez@x.com" } as never)).toBe("JP");
  });
  it("falls back to ?", () => {
    expect(initials(undefined)).toBe("?");
  });
  it("hue is deterministic, case-insensitive and in range", () => {
    const a = avatarHue({ name: null, email: "Ana@X.com" } as never);
    expect(a).toBe(avatarHue({ name: "Other", email: "ana@x.com" }));
    expect(a).toBeGreaterThanOrEqual(0);
    expect(a).toBeLessThan(360);
  });
});
