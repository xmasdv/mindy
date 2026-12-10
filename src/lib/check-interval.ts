/** How an account looks for new mail: a live connection or a periodic check. */
export interface CheckOption {
  /** Select value: "auto" or the number of minutes. */
  value: string;
  minutes: number | null;
  en: string;
  es: string;
}

export const CHECK_OPTIONS: CheckOption[] = [
  { value: "auto", minutes: null, en: "Automatic (instant)", es: "Automático (instantáneo)" },
  { value: "1", minutes: 1, en: "Every 1 min", es: "Cada 1 min" },
  { value: "3", minutes: 3, en: "Every 3 min", es: "Cada 3 min" },
  { value: "5", minutes: 5, en: "Every 5 min", es: "Cada 5 min" },
  { value: "10", minutes: 10, en: "Every 10 min", es: "Cada 10 min" },
];

/** The select value for an account's saved setting; unknown values fall back to automatic. */
export function checkValue(minutes: number | null | undefined): string {
  return CHECK_OPTIONS.find((o) => o.minutes === (minutes ?? null))?.value ?? "auto";
}

/** The saved setting for a select value; null means automatic. */
export function parseCheckValue(value: string): number | null {
  return CHECK_OPTIONS.find((o) => o.value === value)?.minutes ?? null;
}
