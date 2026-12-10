// Pure helpers for the message list: quick filters, context-menu targets,
// list keys and the "mark as read" setting. Nothing here touches the DOM or the store.

export type QuickFilter = "all" | "unread" | "flagged" | "attachments";

export const QUICK_FILTERS: readonly QuickFilter[] = ["all", "unread", "flagged", "attachments"];

/** The summary fields a quick filter reads. `hasAttachments` is only known when the list provides it. */
export interface FilterableMessage {
  seen: boolean;
  flagged: boolean;
  hasAttachments?: boolean;
}

/** Filters the loaded list. `keep` rows stay visible (e.g. the open message that just became read). */
export function filterMessages<T extends FilterableMessage>(messages: T[], filter: QuickFilter, keep?: (message: T) => boolean): T[] {
  if (filter === "all") return messages;
  return messages.filter((m) => {
    if (keep?.(m)) return true;
    if (filter === "unread") return !m.seen;
    if (filter === "flagged") return m.flagged;
    return !!m.hasAttachments;
  });
}

/** Rows a context-menu action applies to: the selection if the clicked row is in it, else the clicked row. */
export function actionRows(clicked: number, selected: number[]): number[] {
  return selected.includes(clicked) ? [...selected] : [clicked];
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
