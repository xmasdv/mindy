import { describe, expect, it } from "vitest";
import { dateOf, nextOccurrence, parseDay } from "./dates";

describe("parseDay", () => {
  it("reads a full day and a day without a year", () => {
    expect(parseDay("1990-05-14")).toEqual({ month: 5, day: 14, year: 1990 });
    expect(parseDay("--03-09")).toEqual({ month: 3, day: 9, year: null });
  });

  it("refuses text that is not a real calendar day", () => {
    expect(parseDay("1990-02-30")).toBeNull();
    expect(parseDay("mañana")).toBeNull();
    expect(parseDay("")).toBeNull();
  });
});

describe("nextOccurrence", () => {
  const today = new Date(2026, 11, 16); // 16 Dec 2026, local

  it("counts the days to the next birthday this year", () => {
    // 16 Dec to 9 Mar: 15 days left in December, 31 in January, 28 in February, plus 9.
    expect(nextOccurrence("--03-09", today)).toEqual({ month: 3, day: 9, days: 83 });
  });

  it("is zero on the day itself and one the day before", () => {
    expect(nextOccurrence("--12-16", today)?.days).toBe(0);
    expect(nextOccurrence("--12-17", today)?.days).toBe(1);
  });

  it("rolls over to next year once the day has passed", () => {
    expect(nextOccurrence("--01-02", today)?.days).toBe(17);
  });

  it("returns null for a stored value that is not a day", () => {
    expect(nextOccurrence("nope", today)).toBeNull();
  });
});

describe("dateOf", () => {
  it("gives a local date at noon so it does not shift by a day", () => {
    const d = dateOf("1990-05-14");
    expect(d?.getFullYear()).toBe(1990);
    expect(d?.getMonth()).toBe(4);
    expect(d?.getDate()).toBe(14);
    expect(d?.getHours()).toBe(12);
  });

  it("gives a date for a day without a year, Feb 29 included", () => {
    expect(dateOf("--02-29")?.getMonth()).toBe(1);
    expect(dateOf("--02-29")?.getDate()).toBe(29);
  });
});
