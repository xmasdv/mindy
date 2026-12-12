// Theme registry (S2). A UI preference in localStorage, never mail data (S4).
// Adding a theme = one entry in THEMES + one `[data-palette="<id>"]` block in app.css. The picker's
// swatches read that theme's own tokens (a swatch element carries data-theme + data-palette), so no
// colour is repeated here.
import { tFor, type MessageKey } from "./i18n";

export type Scheme = "light" | "dark";
export type ThemeScheme = Scheme | "system";
export type ThemePref = "system" | (typeof THEMES)[number]["id"];

export interface ThemeDef {
  id: string;
  label: { en: string; es: string };
  scheme: ThemeScheme;
}

const label = (key: MessageKey) => ({ en: tFor("en", key), es: tFor("es-419", key) });

export const THEMES = [
  { id: "light", label: label("theme.light"), scheme: "light" },
  { id: "dark", label: label("theme.dark"), scheme: "dark" },
  { id: "brisa", label: label("theme.brisa"), scheme: "light" },
  { id: "aire", label: label("theme.aire"), scheme: "light" },
  { id: "cristal", label: label("theme.cristal"), scheme: "system" },
] as const satisfies readonly ThemeDef[];

export const THEME_LABEL_KEYS: Record<ThemePref, MessageKey> = {
  system: "theme.system",
  light: "theme.light",
  dark: "theme.dark",
  brisa: "theme.brisa",
  aire: "theme.aire",
  cristal: "theme.cristal",
};

export const SYSTEM_LABEL = label(THEME_LABEL_KEYS.system);
export const THEME_KEY = "mindy.ui.theme";
export const DARK_MESSAGES_KEY = "mindy.ui.darkMessages";

export type Resolved = { scheme: Scheme; palette: string };

export function getTheme(id: string): ThemeDef | undefined {
  return (THEMES as readonly ThemeDef[]).find((t) => t.id === id);
}

/** Unknown or missing saved values fall back to "system". */
export function parseTheme(value: unknown): ThemePref {
  return typeof value === "string" && (value === "system" || getTheme(value)) ? (value as ThemePref) : "system";
}

/** Whether the selected theme preference follows the OS light/dark setting. */
export function themeFollowsSystem(pref: ThemePref): boolean {
  return pref === "system" || getTheme(pref)?.scheme === "system";
}

/** System follows Windows between the plain light and dark themes; Cristal follows between its own light and dark variants. */
export function resolveTheme(pref: ThemePref, systemDark: boolean): Resolved {
  const id = pref === "system" ? (systemDark ? "dark" : "light") : pref;
  const def = getTheme(id) ?? getTheme(systemDark ? "dark" : "light")!;
  const scheme: Scheme = def.scheme === "system" ? (systemDark ? "dark" : "light") : def.scheme;
  return { scheme, palette: def.id };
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

/** Defaults to true; only an explicit saved `"false"` turns dark-mode message rendering off. */
export function parseDarkMessages(value: unknown): boolean {
  return value !== "false";
}

export function loadDarkMessages(storage: Store | null | undefined): boolean {
  try {
    return parseDarkMessages(storage?.getItem(DARK_MESSAGES_KEY));
  } catch {
    return true;
  }
}

export function saveDarkMessages(storage: Store | null | undefined, enabled: boolean): void {
  try {
    storage?.setItem(DARK_MESSAGES_KEY, enabled ? "true" : "false");
  } catch {
    /* storage unavailable */
  }
}
