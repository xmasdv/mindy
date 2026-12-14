// Pure helpers for the message list: quick filters, context-menu targets,
// list keys and the "mark as read" setting. Nothing here touches the DOM or the store.
import { t, tFor } from "./i18n";

export type QuickFilter = "all" | "unread" | "flagged" | "attachments";

export const QUICK_FILTERS: readonly QuickFilter[] = ["all", "unread", "flagged", "attachments"];

/** The summary fields a quick filter reads. `hasAttachments` is only known when the list provides it. */
export interface FilterableMessage {
  seen: boolean;
  flagged: boolean;
  hasAttachments?: boolean;
}

/** Whether a message matches a quick filter chip. */
export function matchesQuickFilter(m: FilterableMessage, filter: QuickFilter): boolean {
  if (filter === "all") return true;
  if (filter === "unread") return !m.seen;
  if (filter === "flagged") return m.flagged;
  return !!m.hasAttachments;
}

/** Filters the loaded list. `keep` rows stay visible (e.g. the open message that just became read). */
export function filterMessages<T extends FilterableMessage>(messages: T[], filter: QuickFilter, keep?: (message: T) => boolean): T[] {
  if (filter === "all") return messages;
  return messages.filter((m) => keep?.(m) || matchesQuickFilter(m, filter));
}

/** Rows a context-menu action applies to: the selection if the clicked row is in it, else the clicked row. */
export function actionRows(clicked: string, selected: ReadonlySet<string>): string[] {
  return selected.has(clicked) ? [...selected] : [clicked];
}

/**
 * The rows a keyboard shortcut acts on: the whole selection when there is one (wherever the cursor is,
 * or with no cursor at all), otherwise the cursor row.
 */
export function keyboardRows(cursor: string | null, selected: ReadonlySet<string>): string[] {
  if (selected.size) return [...selected];
  return cursor === null ? [] : [cursor];
}

/** Whether deleting these folders' messages is permanent (the Trash itself). */
export function deleteNeedsConfirm(roles: (string | null | undefined)[]): boolean {
  return roles.some((role) => role === "trash");
}

export function deleteSummaryMessage(deleted: number, failed: number, permanent: boolean): string {
  const base = t(permanent ? "delete.summary.deleted" : "delete.summary.trashed", { count: deleted });
  return failed ? t("delete.summary.withFailed", { base, failed }) : base;
}

export function deleteSummary(deleted: number, failed: number, permanent: boolean): { en: string; es: string } {
  const key = permanent ? "delete.summary.deleted" : "delete.summary.trashed";
  const en = tFor("en", key, { count: deleted });
  const es = tFor("es-419", key, { count: deleted });
  return failed
    ? { en: tFor("en", "delete.summary.withFailed", { base: en, failed }), es: tFor("es-419", "delete.summary.withFailed", { base: es, failed }) }
    : { en, es };
}

/** The reader replaces the list only when the reading pane is hidden; then it needs a way back. */
export function showBackToList(pane: string): boolean {
  return pane === "hidden";
}

export type ReadMode = "open" | "delay" | "manual";

export interface ReadingSettings {
  mode: ReadMode;
  /** Seconds a message must stay open before it is marked read (mode "delay"). */
  seconds: number;
}

export const DEFAULT_READING: ReadingSettings = { mode: "open", seconds: 2 };
export const MIN_READ_SECONDS = 1;
export const MAX_READ_SECONDS = 60;

export function clampSeconds(value: unknown): number {
  const n = typeof value === "number" ? value : Number.NaN;
  if (!Number.isFinite(n)) return DEFAULT_READING.seconds;
  return Math.min(MAX_READ_SECONDS, Math.max(MIN_READ_SECONDS, Math.round(n)));
}

/** Reads the stored setting; anything invalid falls back to the defaults. */
export function parseReading(raw: string | null | undefined): ReadingSettings {
  try {
    const data = JSON.parse(raw ?? "null") as Partial<ReadingSettings> | null;
    const mode = data?.mode === "open" || data?.mode === "delay" || data?.mode === "manual" ? data.mode : DEFAULT_READING.mode;
    return { mode, seconds: clampSeconds(data?.seconds) };
  } catch {
    return { ...DEFAULT_READING };
  }
}

export interface ListKeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

/** Ctrl+A / Esc inside the list. Never while typing in an input. */
export function listKeyAction(event: ListKeyLike, typing: boolean, selectedCount: number): "selectAll" | "clearSelection" | null {
  if (typing || event.altKey) return null;
  const ctrl = event.ctrlKey || event.metaKey;
  if (ctrl && !event.shiftKey && event.key.toLowerCase() === "a") return "selectAll";
  if (!ctrl && !event.shiftKey && event.key === "Escape" && selectedCount > 0) return "clearSelection";
  return null;
}
