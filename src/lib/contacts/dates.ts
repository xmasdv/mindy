// Birthdays and anniversaries as stored: "YYYY-MM-DD", or "--MM-DD" when the year is not known.
// Pure: the caller passes "today", so the countdown is testable.

export interface DayValue {
  month: number;
  day: number;
  year: number | null;
}

/** A stored day, or null when the text is not a day (a real calendar day only, as the editor checks). */
export function parseDay(value: string): DayValue | null {
  const text = value.trim();
  const full = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  const yearless = /^--(\d{2})-(\d{2})$/.exec(text);
  if (!full && !yearless) return null;
  const year = full ? Number(full[1]) : null;
  const month = Number(full ? full[2] : yearless?.[1]);
  const day = Number(full ? full[3] : yearless?.[2]);
  const probe = new Date(Date.UTC(year ?? 2000, month - 1, day));
  if (probe.getUTCMonth() !== month - 1 || probe.getUTCDate() !== day) return null;
  return { month, day, year };
}

/**
 * The next occurrence of a stored day, counted from `today` (local calendar days). `days` is 0 on the day
 * itself. Returns null when the text is not a day. Feb 29 in a common year counts as Mar 1.
 */
export function nextOccurrence(value: string, today: Date): { month: number; day: number; days: number } | null {
  const parsed = parseDay(value);
  if (!parsed) return null;
  const todayUtc = Date.UTC(today.getFullYear(), today.getMonth(), today.getDate());
  let target = Date.UTC(today.getFullYear(), parsed.month - 1, parsed.day);
  if (target < todayUtc) target = Date.UTC(today.getFullYear() + 1, parsed.month - 1, parsed.day);
  return { month: parsed.month, day: parsed.day, days: Math.round((target - todayUtc) / 86_400_000) };
}

/**
 * A stored day as a local date, for the locale's month names ("9 de marzo"). Without a stored year, a leap
 * year stands in so Feb 29 still formats. Noon avoids a day shift across time zones.
 */
export function dateOf(value: string): Date | null {
  const parsed = parseDay(value);
  if (!parsed) return null;
  return new Date(parsed.year ?? 2000, parsed.month - 1, parsed.day, 12);
}
