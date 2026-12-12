// Virtual list math for the message list: the flat sequence of date headers and message rows, their
// heights and offsets, the slice that is on screen, and the scroll offset that reveals an item.
// Pure (no DOM): the component measures rendered rows and feeds the heights back in.
import type { DateGroup } from "./date-groups";

/** Viewport height used while the list has no layout (tests, first paint). */
export const FALLBACK_VIEWPORT_HEIGHT = 800;
/** Items rendered beyond each edge of the viewport, so fast scrolling does not show blank space. */
export const OVERSCAN_ITEMS = 10;
/** The list's `scroll-padding-top`: a revealed row keeps clear of the sticky date header. */
export const SCROLL_PADDING_TOP = 28;

export interface GroupItem {
  kind: "group";
  /** Unique across the flat list, and the key of its measured height. */
  key: string;
  label: string;
}

export interface RowItem<T> {
  kind: "row";
  /** Unique across the flat list, and the key of its measured height. */
  key: string;
  row: T;
  /** 1-based position among the message rows (group headers are not rows): the ARIA row index. */
  rowIndex: number;
}

export type VirtualItem<T> = GroupItem | RowItem<T>;

/** One date group as it is on screen: its header, and the rows of it that are rendered. */
export interface Section<T> {
  group: GroupItem;
  rows: RowItem<T>[];
  /** Space for the rows above the first rendered one (or for all of them when none is rendered). */
  padBefore: number;
  /** Space for the rows below the last rendered one. */
  padAfter: number;
}

export interface Windowed<T> {
  /** Space above the first section. */
  leading: number;
  sections: Section<T>[];
  /** Space below the last section. */
  trailing: number;
}

/** Keys are prefixed so a date group and a row can never share a measured height. */
export function flattenGroups<T extends { id: string }>(groups: DateGroup<T>[]): VirtualItem<T>[] {
  const items: VirtualItem<T>[] = [];
  let rowIndex = 0;
  for (const group of groups) {
    items.push({ kind: "group", key: `group:${group.key}`, label: group.label });
    for (const row of group.items) {
      rowIndex += 1;
      items.push({ kind: "row", key: `row:${row.id}`, row, rowIndex });
    }
  }
  return items;
}

/**
 * Offsets of every item: `offsets[i]` is the top of item `i`, and `offsets[items.length]` is the total height.
 * A measured height wins; an unmeasured item takes the mean of the measured items of its kind (so a uniform
 * list estimates exactly), or the given default while nothing of that kind is measured yet.
 */
export function layoutOffsets<T>(
  items: VirtualItem<T>[],
  measured: ReadonlyMap<string, number>,
  defaults: { row: number; group: number },
): number[] {
  const sums = { row: 0, group: 0 };
  const counts = { row: 0, group: 0 };
  for (const item of items) {
    const h = measured.get(item.key);
    if (h === undefined) continue;
    sums[item.kind] += h;
    counts[item.kind] += 1;
  }
  const typical = {
    row: counts.row ? sums.row / counts.row : defaults.row,
    group: counts.group ? sums.group / counts.group : defaults.group,
  };
  const offsets = new Array<number>(items.length + 1);
  offsets[0] = 0;
  items.forEach((item, i) => {
    offsets[i + 1] = offsets[i] + (measured.get(item.key) ?? typical[item.kind]);
  });
  return offsets;
}

/** The index of the item that covers position `y` (clamped to the list). */
function indexAt(offsets: number[], y: number): number {
  const n = offsets.length - 1;
  let lo = 0;
  let hi = n; // first index whose top is above y, searched in [0, n)
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (offsets[mid] <= y) lo = mid + 1;
    else hi = mid;
  }
  return Math.min(Math.max(lo - 1, 0), n - 1);
}

/**
 * The item range `[start, end)` to render: the items on screen, plus `overscan` items on each side.
 * A list with no layout (viewport height 0) is taken to be `FALLBACK_VIEWPORT_HEIGHT` tall.
 */
export function visibleRange(
  offsets: number[],
  scrollTop: number,
  viewportHeight: number,
  overscan = OVERSCAN_ITEMS,
): { start: number; end: number } {
  const n = offsets.length - 1;
  if (n <= 0) return { start: 0, end: 0 };
  const height = viewportHeight > 0 ? viewportHeight : FALLBACK_VIEWPORT_HEIGHT;
  const top = Math.max(0, scrollTop);
  const first = indexAt(offsets, top);
  const last = indexAt(offsets, top + height);
  return { start: Math.max(0, first - overscan), end: Math.min(n, last + 1 + overscan) };
}

/**
 * Splits the items in `[start, end)` into the date sections they touch. Every touched section renders its
 * header (so the sticky header keeps working), the rows of it inside the range, and spacers for the rest,
 * which keeps every rendered element at the place it has in the full list.
 */
export function windowSections<T>(items: VirtualItem<T>[], offsets: number[], start: number, end: number): Windowed<T> {
  const n = items.length;
  if (n === 0 || start >= end) return { leading: offsets[n] ?? 0, sections: [], trailing: 0 };
  // The section that holds `start` begins at its header, which may be above the range.
  let p = start;
  while (p > 0 && items[p].kind !== "group") p -= 1;
  const leading = offsets[p];
  const sections: Section<T>[] = [];
  while (p < end && p < n) {
    const group = items[p] as GroupItem;
    let q = p + 1;
    while (q < n && items[q].kind === "row") q += 1;
    const rowsFrom = Math.max(p + 1, start);
    const rowsTo = Math.min(q, end);
    const headEnd = offsets[p + 1];
    const rows: RowItem<T>[] = [];
    for (let i = rowsFrom; i < rowsTo; i += 1) rows.push(items[i] as RowItem<T>);
    sections.push(
      rows.length
        ? { group, rows, padBefore: offsets[rowsFrom] - headEnd, padAfter: offsets[q] - offsets[rowsTo] }
        : { group, rows, padBefore: offsets[q] - headEnd, padAfter: 0 },
    );
    p = q;
  }
  return { leading, sections, trailing: offsets[n] - offsets[p] };
}

/**
 * The scroll offset that brings item `index` into view, with the nearest-edge rule of `scrollIntoView`:
 * unchanged when the item is already fully visible. Works for items that are not rendered.
 */
export function scrollTopToReveal(
  offsets: number[],
  index: number,
  scrollTop: number,
  viewportHeight: number,
  paddingTop = SCROLL_PADDING_TOP,
): number {
  const height = viewportHeight > 0 ? viewportHeight : FALLBACK_VIEWPORT_HEIGHT;
  const top = offsets[index];
  const bottom = offsets[index + 1];
  if (top - paddingTop < scrollTop) return Math.max(0, top - paddingTop);
  if (bottom > scrollTop + height) return bottom - height;
  return scrollTop;
}
