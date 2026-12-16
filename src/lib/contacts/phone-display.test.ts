import { describe, expect, it } from "vitest";
import { displayPhone } from "./phone";

describe("displayPhone", () => {
  it("writes an Argentine mobile as +54 9 <area> <number>, with the 15 dropped", () => {
    expect(displayPhone("+54 9 11 4444-0199")).toBe("+54 9 11 4444-0199");
    expect(displayPhone("011 15 4444-0199")).toBe("+54 9 11 4444-0199");
    expect(displayPhone("+54 9 351 1234567")).toBe("+54 9 351 123-4567");
  });

  it("writes an Argentine landline as +54 <area> <number>", () => {
    expect(displayPhone("11 4444-0199")).toBe("+54 11 4444-0199");
    expect(displayPhone("+541144440199")).toBe("+54 11 4444-0199");
  });

  it("groups other countries in blocks of three, merging a short last block", () => {
    expect(displayPhone("+34 612 345 678", "ES")).toBe("+34 612 345 678");
    expect(displayPhone("612345678", "ES")).toBe("+34 612 345 678");
    expect(displayPhone("5550123", "US")).toBe("+1 555 0123");
  });

  it("shows text that is not a number as typed", () => {
    expect(displayPhone("  Oficina  ")).toBe("Oficina");
    expect(displayPhone("12", "AR")).toBe("12");
  });
});
