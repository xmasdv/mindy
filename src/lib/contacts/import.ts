// The import wizard's rules (2.0 #230), kept apart from the component so they can be tested alone: which rows a
// filter shows, what a commit writes, and the message of each status and problem. The wizard holds the state.

import type { MessageKey } from "#lib/i18n";
import type { DuplicateAction, ImportFormat, ImportPreview, PreviewRow, ProblemCode, RowDecision, RowStatus } from "#lib/ipc-types.generated";

/** The filter chips of the preview. */
export type ImportFilter = "all" | "new" | "duplicate" | "problem";

/** The choices for a duplicate, in the order the wizard shows them. */
export const DUPLICATE_ACTIONS: readonly DuplicateAction[] = ["merge", "skip", "keep_both"];

/** Per-row choices for duplicates: only the rows the user changed. Keys are row indexes. */
export type Overrides = Readonly<Record<number, DuplicateAction>>;

/** The rows a filter chip shows, in file order. */
export function filterRows(rows: readonly PreviewRow[], filter: ImportFilter): PreviewRow[] {
  if (filter === "new") return rows.filter((row) => row.status === "new");
  if (filter === "duplicate") return rows.filter((row) => row.status === "duplicate");
  if (filter === "problem") return rows.filter((row) => row.problem !== null);
  return [...rows];
}

/** The chip counts: the backend's exact totals (the list can stop short of every row). */
export function chipCounts(preview: Pick<ImportPreview, "total" | "newCount" | "duplicateCount" | "problemCount">): Record<ImportFilter, number> {
  return { all: preview.total, new: preview.newCount, duplicate: preview.duplicateCount, problem: preview.problemCount };
}

/** The action a duplicate row gets: its own choice when it has one, else the default. */
export function actionFor(row: PreviewRow, defaultAction: DuplicateAction, overrides: Overrides): DuplicateAction {
  return overrides[row.index] ?? defaultAction;
}

/**
 * How many contacts a commit with these choices adds or changes. Every new row writes; a duplicate writes unless it is
 * skipped. Only rows the user changed differ from the default, and those rows are always in `rows`, so the exact total
 * is the backend's count plus the change those rows make.
 */
export function willWriteTotal(
  preview: Pick<ImportPreview, "newCount" | "duplicateCount">,
  rows: readonly PreviewRow[],
  defaultAction: DuplicateAction,
  overrides: Overrides,
): number {
  const base = preview.newCount + (defaultAction === "skip" ? 0 : preview.duplicateCount);
  let change = 0;
  for (const row of rows) {
    const own = overrides[row.index];
    if (row.status !== "duplicate" || own === undefined) continue;
    change += (own === "skip" ? 0 : 1) - (defaultAction === "skip" ? 0 : 1);
  }
  return base + change;
}

/** The per-row choices a commit sends, in row order. */
export function decisionsFor(overrides: Overrides): RowDecision[] {
  return Object.entries(overrides)
    .map(([index, action]) => ({ index: Number(index), action }))
    .sort((a, b) => a.index - b.index);
}

/** Where a row is in the file: a card for vCard, a line for CSV. */
export function placeKey(format: ImportFormat): "contacts.import.rowCard" | "contacts.import.rowLine" {
  return format === "vcard" ? "contacts.import.rowCard" : "contacts.import.rowLine";
}

const STATUS_KEYS: Record<RowStatus, MessageKey> = {
  new: "contacts.import.status.new",
  duplicate: "contacts.import.status.duplicate",
  dropped: "contacts.import.status.dropped",
};

/** The label of a row's status. */
export function statusKey(status: RowStatus): MessageKey {
  return STATUS_KEYS[status];
}

const PROBLEM_KEYS: Record<ProblemCode, MessageKey> = {
  missing_end: "contacts.import.problem.missing_end",
  no_name: "contacts.import.problem.no_name",
  invalid_value: "contacts.import.problem.invalid_value",
  invalid: "contacts.import.problem.invalid",
  bad_photo: "contacts.import.problem.bad_photo",
  photo_too_large: "contacts.import.problem.photo_too_large",
  bad_birthday: "contacts.import.problem.bad_birthday",
};

/** What a problem means for the row, in plain words. */
export function problemKey(problem: ProblemCode): MessageKey {
  return PROBLEM_KEYS[problem];
}
