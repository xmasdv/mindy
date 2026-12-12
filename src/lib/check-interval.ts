import { tFor, type MessageKey } from "./i18n";

/** How an account looks for new mail: a live connection or a periodic check. */
export interface CheckOption {
  /** Select value: "auto" or the number of minutes. */
  value: string;
  minutes: number | null;
  labelKey: MessageKey;
  en: string;
  es: string;
}

const option = (value: string, minutes: number | null, labelKey: MessageKey): CheckOption => ({
  value,
  minutes,
  labelKey,
  en: tFor("en", labelKey),
  es: tFor("es-419", labelKey),
});

export const CHECK_OPTIONS: CheckOption[] = [
  option("auto", null, "checkInterval.auto"),
  option("1", 1, "checkInterval.1"),
  option("3", 3, "checkInterval.3"),
  option("5", 5, "checkInterval.5"),
  option("10", 10, "checkInterval.10"),
];

/** The select value for an account's saved setting; unknown values fall back to automatic. */
export function checkValue(minutes: number | null | undefined): string {
  return CHECK_OPTIONS.find((o) => o.minutes === (minutes ?? null))?.value ?? "auto";
}

/** The saved setting for a select value; null means automatic. */
export function parseCheckValue(value: string): number | null {
  return CHECK_OPTIONS.find((o) => o.value === value)?.minutes ?? null;
}
