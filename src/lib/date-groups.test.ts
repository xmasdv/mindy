import { describe, expect, it, vi } from "vitest";
import { groupByDate, groupKey, groupLabel } from "./date-groups";

const locale = vi.hoisted(() => ({ value: "es-419" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string, es: string) => (locale.value === "en" ? en : es),
  currentLocale: () => locale.value,
}));

// Wednesday 2025-06-18, local time.
const now = new Date(2025, 5, 18, 15, 0);
const at = (y: number, m: number, d: number, h = 9) => new Date(y, m - 1, d, h).toISOString();

describe("groupKey", () => {
  it("buckets by recency", () => {
    expect(groupKey(at(2025, 6, 18, 0), now)).toBe("today");
    expect(groupKey(at(2025, 6, 17), now)).toBe("yesterday");
    expect(groupKey(at(2025, 6, 16), now)).toBe("week");
    expect(groupKey(at(2025, 6, 15), now)).toBe("month");
    expect(groupKey(at(2025, 6, 1), now)).toBe("month");
    expect(groupKey(at(2025, 5, 31), now)).toBe("2025-5");
    expect(groupKey(at(2024, 12, 25), now)).toBe("2024-12");
  });
  it("treats future dates as today and bad dates as none", () => {
    expect(groupKey(at(2025, 6, 20), now)).toBe("today");
    expect(groupKey(null, now)).toBe("none");
    expect(groupKey("nope", now)).toBe("none");
  });
  it("week boundary on Monday and Sunday", () => {
    const sunday = new Date(2025, 5, 22, 10);
    expect(groupKey(at(2025, 6, 21), sunday)).toBe("yesterday");
    expect(groupKey(at(2025, 6, 16), sunday)).toBe("week");
    expect(groupKey(at(2025, 6, 15), sunday)).toBe("month");
  });
});

describe("groupLabel and groupByDate", () => {
  it("labels in Spanish and English", () => {
    locale.value = "es-419";
    expect(["today", "yesterday", "week", "month"].map(groupLabel)).toEqual(["Hoy", "Ayer", "Esta semana", "Este mes"]);
    expect(groupLabel("2024-12").toLowerCase()).toContain("2024");
    locale.value = "en";
    expect(groupLabel("today")).toBe("Today");
    expect(groupLabel("2024-12")).toContain("December");
    locale.value = "es-419";
  });
  it("groups consecutive messages in order", () => {
    const list = [
      { id: 1, date: at(2025, 6, 18) },
      { id: 2, date: at(2025, 6, 18, 8) },
      { id: 3, date: at(2025, 6, 17) },
      { id: 4, date: at(2025, 3, 2) },
      { id: 5, date: null },
    ];
    const groups = groupByDate(list, now);
    expect(groups.map((g) => g.key)).toEqual(["today", "yesterday", "2025-3", "none"]);
    expect(groups.map((g) => g.items.map((i) => i.id))).toEqual([[1, 2], [3], [4], [5]]);
    expect(groupByDate([], now)).toEqual([]);
  });
});
