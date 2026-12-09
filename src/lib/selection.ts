// Row ids are unique within the current view, including the unified inbox.
export function selectRow(rows: number[], selected: number[], anchor: number | null, row: number, toggle: boolean, range: boolean): { selected: number[]; anchor: number | null } {
  const end = rows.indexOf(row);
  if (end < 0) return { selected, anchor };
  const start = anchor === null ? -1 : rows.indexOf(anchor);
  if (range && start >= 0) {
    return { selected: rows.slice(Math.min(start, end), Math.max(start, end) + 1), anchor };
  }
  if (toggle) {
    return { selected: selected.includes(row) ? selected.filter((id) => id !== row) : [...selected, row], anchor: row };
  }
  return { selected: [row], anchor: row };
}
