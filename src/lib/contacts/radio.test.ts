import { describe, expect, it } from "vitest";
import { isTabStop, radioTarget } from "./radio";

describe("radioTarget", () => {
  it("moves forward and back with the arrows, and wraps at both ends", () => {
    expect(radioTarget("ArrowRight", 0, 3)).toBe(1);
    expect(radioTarget("ArrowDown", 1, 3)).toBe(2);
    expect(radioTarget("ArrowRight", 2, 3)).toBe(0);
    expect(radioTarget("ArrowLeft", 0, 3)).toBe(2);
    expect(radioTarget("ArrowUp", 2, 3)).toBe(1);
  });

  it("jumps to the ends with Home and End", () => {
    expect(radioTarget("Home", 2, 3)).toBe(0);
    expect(radioTarget("End", 0, 3)).toBe(2);
  });

  it("returns null for other keys and for an empty group", () => {
    expect(radioTarget("Enter", 0, 3)).toBeNull();
    expect(radioTarget("a", 0, 3)).toBeNull();
    expect(radioTarget("ArrowRight", 0, 0)).toBeNull();
  });
});

describe("isTabStop", () => {
  const values = ["merge", "skip", "keep_both"] as const;

  it("is the checked radio only, so the group has one tab stop", () => {
    expect(values.map((v, i) => isTabStop(v, "skip", values, i))).toEqual([false, true, false]);
  });

  it("falls back to the first radio when the current value is not in the group", () => {
    expect(values.map((v, i) => isTabStop(v, "gone" as (typeof values)[number], values, i))).toEqual([true, false, false]);
  });
});
