// Search across all accounts: the filter model of the popover next to the search box.
// Pure helpers only; the store runs the search and the backend does the matching.
import type { SearchFilters, SearchScope } from "./types";

export type DatePreset = "any" | "7d" | "30d" | "year" | "custom";

/** What the filter popover edits. */
export interface SearchOptions {
  from: string;
  date: DatePreset;
  /** `YYYY-MM-DD`, used with the "custom" preset. */
  customSince: string;
  hasAttachments: boolean;
  unread: boolean;
  scope: SearchScope;
}

export const MAX_SEARCH_RESULTS = 200;

export const defaultOptions = (): SearchOptions => ({
  from: "",
  date: "any",
  customSince: "",
  hasAttachments: false,
  unread: false,
  scope: "inboxes",
});

const pad = (n: number) => String(n).padStart(2, "0");

/** Local calendar day as `YYYY-MM-DD`. */
export function isoDay(date: Date): string {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/** The first day included by a date preset, or null for "any" (and for an unusable custom date). */
export function sinceFor(date: DatePreset, customSince: string, now: Date = new Date()): string | null {
  if (date === "any") return null;
  if (date === "custom") return /^\d{4}-\d{2}-\d{2}$/.test(customSince) ? customSince : null;
  if (date === "year") return `${now.getFullYear()}-01-01`;
  const back = new Date(now.getFullYear(), now.getMonth(), now.getDate() - (date === "7d" ? 7 : 30));
  return isoDay(back);
}

export function toFilters(options: SearchOptions, now: Date = new Date()): SearchFilters {
  return {
    from: options.from.trim() || null,
    since: sinceFor(options.date, options.customSince, now),
    hasAttachments: options.hasAttachments,
    unread: options.unread,
  };
}

/** The backend refuses a search with neither text nor any filter. */
export function hasCriteria(query: string, filters: SearchFilters): boolean {
  return !!query.trim() || !!filters.from || !!filters.since || filters.hasAttachments || filters.unread;
}

/** How many filters are on (shown on the popover button). The scope is not a filter. */
export function activeFilterCount(options: SearchOptions, now: Date = new Date()): number {
  const f = toFilters(options, now);
  return [f.from, f.since, f.hasAttachments, f.unread].filter(Boolean).length;
}

const SCOPE_KEY = "mindy.ui.searchScope";

export function parseScope(value: unknown): SearchScope {
  return value === "all" ? "all" : "inboxes";
}

export function loadScope(): SearchScope {
  try {
    return parseScope(localStorage.getItem(SCOPE_KEY));
  } catch {
    return "inboxes";
  }
}

export function saveScope(scope: SearchScope) {
  try {
    localStorage.setItem(SCOPE_KEY, scope);
  } catch {
    /* storage unavailable */
  }
}
