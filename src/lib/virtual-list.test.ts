import { describe, expect, it } from "vitest";
import type { DateGroup } from "./date-groups";
import { FALLBACK_VIEWPORT_HEIGHT, flattenGroups, layoutOffsets, scrollTopToReveal, visibleRange, windowSections, type VirtualItem } from "./virtual-list";

type Msg = { id: string };
const group = (key: string, ids: string[]): DateGroup<Msg> => ({ key, label: key.toUpperCase(), items: ids.map((id) => ({ id })) });
const DEFAULTS = { row: 70, group: 28 };

/** Offsets for a flat list with every item at its default height (no measurements). */
const plain = (items: VirtualItem<Msg>[]) => layoutOffsets(items, new Map(), DEFAULTS);

describe("flattenGroups", () => {
  it("interleaves a header before each group's rows and numbers only the rows, from 1", () => {
    const items = flattenGroups([group("today", ["a", "b"]), group("week", ["c"])]);
    expect(items.map((i) => (i.kind === "group" ? `G:${i.label}` : `R:${i.rowIndex}`))).toEqual(["G:TODAY", "R:1", "R:2", "G:WEEK", "R:3"]);
  });

  it("gives every item a key that cannot collide between a header and a row", () => {
    const items = flattenGroups([group("today", ["today"])]);
    expect(new Set(items.map((i) => i.key)).size).toBe(items.length);
  });

  it("returns nothing for an empty list", () => {
    expect(flattenGroups([])).toEqual([]);
  });
});

describe("layoutOffsets", () => {
  it("stacks every item at its default height when nothing is measured", () => {
    const items = flattenGroups([group("today", ["a", "b"])]);
    expect(plain(items)).toEqual([0, 28, 98, 168]);
  });

  it("uses a measured height for its item and the mean of the measured rows for the others", () => {
    const items = flattenGroups([group("today", ["a", "b", "c"])]);
    const measured = new Map([["row:a", 60], ["row:b", 80]]);
    const offsets = layoutOffsets(items, measured, DEFAULTS);
    // header 28 (no header measured), rows 60, 80 and the mean 70 for c.
    expect(offsets).toEqual([0, 28, 88, 168, 238]);
  });

  it("estimates a uniform list exactly from a few measured rows", () => {
    const items = flattenGroups([group("today", ["a", "b", "c", "d"])]);
    const offsets = layoutOffsets(items, new Map([["row:a", 40], ["row:b", 40]]), DEFAULTS);
    expect(offsets[items.length]).toBe(28 + 40 * 4);
  });

  it("has one more offset than there are items", () => {
    expect(plain([])).toEqual([0]);
  });
});

describe("visibleRange", () => {
  // 100 rows of 70px with no headers: item i starts at 70 * i.
  const items = flattenGroups([group("all", Array.from({ length: 100 }, (_, i) => `m${i}`))]);
  const offsets = plain(items);
  const rowsAt = (scrollTop: number, viewport: number, overscan = 2) => visibleRange(offsets, scrollTop, viewport, overscan);

  it("renders the items on screen plus the overscan on each side", () => {
    // Viewport 700px from the top: header 0 and rows 1..10 touch it, rows up to index 10 (top 700) included.
    expect(rowsAt(0, 700, 2)).toEqual({ start: 0, end: 13 });
  });

  it("moves with the scroll position", () => {
    // Scrolled to 3500px: the item at 3500 is index 50.
    const { start, end } = rowsAt(3500, 700, 2);
    expect(start).toBe(48);
    expect(end).toBe(63);
  });

  it("clamps at both ends of the list", () => {
    expect(rowsAt(-50, 700, 3).start).toBe(0);
    const end = rowsAt(1e9, 700, 3);
    expect(end.end).toBe(items.length);
    expect(end.start).toBeLessThan(items.length);
  });

  it("uses the default overscan of OVERSCAN_ITEMS when none is given", () => {
    // 800px fallback: the items touching 0..800 are 0..12, plus 10 overscan items below.
    const { start, end } = visibleRange(offsets, 0, 0);
    expect(start).toBe(0);
    expect(end).toBe(23);
  });

  it("falls back to a default viewport when the list has no layout (zero height, as in jsdom)", () => {
    const zero = visibleRange(offsets, 0, 0, 0);
    const explicit = visibleRange(offsets, 0, FALLBACK_VIEWPORT_HEIGHT, 0);
    expect(zero).toEqual(explicit);
    expect(zero.end).toBeGreaterThan(5);
    expect(zero.end).toBeLessThan(items.length);
  });

  it("is empty for an empty list", () => {
    expect(visibleRange([0], 0, 500)).toEqual({ start: 0, end: 0 });
  });
});

describe("windowSections", () => {
  // Header A (rows a1..a4), header B (rows b1..b3). Heights: headers 28, rows 70.
  const items = flattenGroups([group("A", ["a1", "a2", "a3", "a4"]), group("B", ["b1", "b2", "b3"])]);
  const offsets = plain(items);
  const total = offsets[items.length];
  const keys = (s: { rows: { row: Msg }[] }) => s.rows.map((r) => r.row.id);

  it("renders nothing but the sections it touches, with spacers standing in for the rest", () => {
    // Indices: 0 hA, 1 a1, 2 a2, 3 a3, 4 a4, 5 hB, 6 b1, 7 b2, 8 b3.
    const w = windowSections(items, offsets, 2, 4); // a2, a3
    expect(w.leading).toBe(0);
    expect(w.sections).toHaveLength(1);
    expect(w.sections[0].group.label).toBe("A");
    expect(keys(w.sections[0])).toEqual(["a2", "a3"]);
    expect(w.sections[0].padBefore).toBe(70); // a1 above the window
    expect(w.sections[0].padAfter).toBe(70); // a4 below it
    expect(w.trailing).toBe(offsets[9] - offsets[5]); // all of B
  });

  it("accounts for every pixel: leading + sections + trailing equals the total height", () => {
    for (let start = 0; start < items.length; start += 1) {
      for (let end = start + 1; end <= items.length; end += 1) {
        const w = windowSections(items, offsets, start, end);
        const rendered = w.sections.reduce((sum, s) => sum + 28 + s.padBefore + s.rows.length * 70 + s.padAfter, 0);
        expect(w.leading + rendered + w.trailing).toBe(total);
      }
    }
  });

  it("keeps the header of a section whose header is above the window, so the sticky header still works", () => {
    const w = windowSections(items, offsets, 3, 9); // from a3 to the end
    expect(w.sections.map((s) => s.group.label)).toEqual(["A", "B"]);
    expect(w.leading).toBe(0); // the header of A is at the top of the list
  });

  it("starts the leading spacer at the header of the first section", () => {
    // From b2: header B is above the window, so the spacer is everything above header B.
    const w = windowSections(items, offsets, 7, 9);
    expect(w.leading).toBe(offsets[5]);
    expect(w.sections).toHaveLength(1);
    expect(w.sections[0].group.label).toBe("B");
    expect(keys(w.sections[0])).toEqual(["b2", "b3"]);
    expect(w.sections[0].padBefore).toBe(70);
  });

  it("renders a header alone when the window covers only the header", () => {
    const w = windowSections(items, offsets, 5, 6);
    expect(w.sections).toHaveLength(1);
    expect(w.sections[0].rows).toEqual([]);
    expect(w.sections[0].padBefore).toBe(offsets[9] - offsets[6]);
    expect(w.sections[0].padAfter).toBe(0);
  });

  it("renders no sections for an empty list", () => {
    expect(windowSections([], [0], 0, 0)).toEqual({ leading: 0, sections: [], trailing: 0 });
  });
});

describe("scrollTopToReveal", () => {
  const items = flattenGroups([group("all", Array.from({ length: 50 }, (_, i) => `m${i}`))]);
  const offsets = plain(items);
  // Row k (1-based among rows) is item k: top = 28 + 70 * (k - 1).
  const rowTop = (k: number) => offsets[k];

  it("leaves the scroll position alone when the item is fully visible", () => {
    expect(scrollTopToReveal(offsets, 3, 0, 800)).toBe(0);
  });

  it("scrolls down just enough to show an item below the viewport", () => {
    const index = 30;
    const next = scrollTopToReveal(offsets, index, 0, 500);
    expect(next).toBe(offsets[index + 1] - 500);
    // The target item is the last one fully inside the viewport.
    expect(offsets[index + 1]).toBeLessThanOrEqual(next + 500);
  });

  it("scrolls up to an item above the viewport, keeping the sticky header clear", () => {
    expect(scrollTopToReveal(offsets, 5, 2000, 500)).toBe(rowTop(5) - 28);
  });

  it("works for an item far away while it is not rendered: the caller only needs the offset", () => {
    expect(scrollTopToReveal(offsets, 49, 0, 400)).toBe(offsets[50] - 400);
  });

  it("never returns a negative offset", () => {
    expect(scrollTopToReveal(offsets, 0, 300, 400)).toBe(0);
  });
});
