// Pure selection logic over row ids (a row id is the `refKey` of its message). The selection is a
// Set and positions come from an index map, so no row is ever searched for in an array.

/** Position of every id in `rows` (build once per list, not once per row). */
export function indexMap<T>(rows: readonly T[]): Map<T, number> {
  return new Map(rows.map((id, i) => [id, i]));
}

export function selectRow<T>(
  rows: readonly T[],
  selected: ReadonlySet<T>,
  anchor: T | null,
  row: T,
  toggle: boolean,
  range: boolean,
  index: ReadonlyMap<T, number> = indexMap(rows),
): { selected: Set<T>; anchor: T | null } {
  const end = index.get(row);
  if (end === undefined) return { selected: new Set(selected), anchor };
  const start = anchor === null ? undefined : index.get(anchor);
  if (range && start !== undefined) {
    return { selected: new Set(rows.slice(Math.min(start, end), Math.max(start, end) + 1)), anchor };
  }
  if (toggle) {
    const next = new Set(selected);
    if (!next.delete(row)) next.add(row);
    return { selected: next, anchor: row };
  }
  return { selected: new Set([row]), anchor: row };
}
