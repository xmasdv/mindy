// Theme registry (S2). A UI preference in localStorage, never mail data (S4).
// Adding a theme = one entry in THEMES + one `:root[data-palette="<id>"]` block in app.css.
export type Scheme = "light" | "dark";
export type ThemePref = "system" | (typeof THEMES)[number]["id"];

export interface ThemeDef {
  id: string;
  label: { en: string; es: string };
  scheme: Scheme;
  /** Optional dark counterpart; absent means the stock dark tokens apply. */
  dark?: string;
  /** Preview colors for the picker: [surface, accent]. */
  swatch: [string, string];
}

export const THEMES = [
  { id: "light", label: { en: "Light", es: "Claro" }, scheme: "light", swatch: ["#ffffff", "#0a7f7d"] },
  { id: "dark", label: { en: "Dark", es: "Oscuro" }, scheme: "dark", swatch: ["#0f1828", "#0ea5a4"] },
  { id: "brisa", label: { en: "Brisa", es: "Brisa" }, scheme: "light", swatch: ["#f5f6f8", "#1a69d6"] },
] as const satisfies readonly ThemeDef[];

export const SYSTEM_LABEL = { en: "System", es: "Sistema" };
export const THEME_KEY = "mindy.ui.theme";

export type Resolved = { scheme: Scheme; palette: string };

export function getTheme(id: string): ThemeDef | undefined {
  return (THEMES as readonly ThemeDef[]).find((t) => t.id === id);
}

/** Unknown or missing saved values fall back to "system". */
export function parseTheme(value: unknown): ThemePref {
  return typeof value === "string" && (value === "system" || getTheme(value)) ? (value as ThemePref) : "system";
}

/** System follows Windows between the plain light and dark themes. */
export function resolveTheme(pref: ThemePref, systemDark: boolean): Resolved {
  const id = pref === "system" ? (systemDark ? "dark" : "light") : pref;
  const def = getTheme(id) ?? getTheme(systemDark ? "dark" : "light")!;
  return { scheme: def.scheme, palette: def.id };
}

type Store = Pick<Storage, "getItem" | "setItem">;

export function loadThemePref(storage: Store | null | undefined): ThemePref {
  try {
    return parseTheme(storage?.getItem(THEME_KEY));
  } catch {
    return "system";
  }
}

export function saveThemePref(storage: Store | null | undefined, pref: ThemePref): void {
  try {
    storage?.setItem(THEME_KEY, pref);
  } catch {
    /* storage unavailable */
  }
}
