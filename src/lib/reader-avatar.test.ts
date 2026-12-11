import { describe, expect, it } from "vitest";
import { avatarColor, initials as listInitials } from "./avatar";
import { avatarHue, initials } from "./reader-avatar";

describe("reader avatar (shim over the shared avatar)", () => {
  it("uses the same initials as the list", () => {
    const a = { name: "Ana María López", email: "a@x.com" };
    expect(initials(a)).toBe("AL");
    expect(initials(a)).toBe(listInitials(a));
    expect(initials(undefined)).toBe("?");
  });
  it("hue comes from the shared color, is case-insensitive and in range", () => {
    const h = avatarHue({ name: null, email: "Ana@X.com" } as never);
    expect(h).toBe(avatarHue({ name: "Other", email: "ana@x.com" }));
    expect(h).toBeGreaterThanOrEqual(0);
    expect(h).toBeLessThan(360);
    expect(avatarColor("ana@x.com")).toMatch(/^#/);
  });
});
