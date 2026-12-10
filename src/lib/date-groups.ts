// Groups a newest-first message list under date headers.
import { currentLocale, tr } from "#lib/locale.svelte";

export interface DateGroup<T> {
  /** Stable key, independent of language. */
  key: string;
  label: string;
  items: T[];
}

const DAY = 86_400_000;

function startOfDay(d: Date) {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

/** Language-independent group key: today, yesterday, week, month, YYYY-M or none. */
export function groupKey(iso: string | null, now: Date = new Date()): string {
  const d = iso ? new Date(iso) : null;
  if (!d || Number.isNaN(d.getTime())) return "none";
  const today = startOfDay(now);
  const day = startOfDay(d);
  if (day >= today) return "today";
  if (day === today - DAY) return "yesterday";
  // Calendar week starting Monday.
  const weekStart = today - ((now.getDay() + 6) % 7) * DAY;
  if (day >= weekStart) return "week";
  if (d.getFullYear() === now.getFullYear() && d.getMonth() === now.getMonth()) return "month";
  return `${d.getFullYear()}-${d.getMonth() + 1}`;
}

export function groupLabel(key: string): string {
  switch (key) {
    case "today": return tr("Today", "Hoy");
    case "yesterday": return tr("Yesterday", "Ayer");
    case "week": return tr("This week", "Esta semana");
    case "month": return tr("This month", "Este mes");
    case "none": return tr("No date", "Sin fecha");
  }
  const [year, month] = key.split("-").map(Number);
  const text = new Date(year, month - 1, 1).toLocaleDateString(currentLocale(), { month: "long", year: "numeric" });
  return text.charAt(0).toLocaleUpperCase(currentLocale()) + text.slice(1);
}

/** Splits consecutive items that share a key into groups, keeping order. */
export function groupByDate<T extends { date: string | null }>(items: T[], now: Date = new Date()): DateGroup<T>[] {
  const groups: DateGroup<T>[] = [];
  for (const item of items) {
    const key = groupKey(item.date, now);
    const last = groups[groups.length - 1];
    if (last && last.key === key) last.items.push(item);
    else groups.push({ key, label: groupLabel(key), items: [item] });
  }
  return groups;
}
