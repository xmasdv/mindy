// Theme preference (S12). A UI preference in localStorage, never mail data (S4).
export type ThemePref = "system" | "light" | "dark";
export type ResolvedTheme = "light" | "dark";

const KEY = "mindy.ui.theme";

export function parseTheme(value: unknown): ThemePref {
  return value === "light" || value === "dark" || value === "system" ? value : "system";
}

export function resolveTheme(pref: ThemePref, systemDark: boolean): ResolvedTheme {
  return pref === "system" ? (systemDark ? "dark" : "light") : pref;
}

const media = typeof window !== "undefined" && window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;

function load(): ThemePref {
  try {
    return parseTheme(localStorage.getItem(KEY));
  } catch {
    return "system";
  }
}

class ThemeStore {
  pref = $state<ThemePref>(load());

  get resolved(): ResolvedTheme {
    return resolveTheme(this.pref, media?.matches ?? false);
  }

  set(pref: ThemePref) {
    this.pref = pref;
    try {
      localStorage.setItem(KEY, pref);
    } catch {
      /* storage unavailable */
    }
    this.apply();
  }

  apply() {
    if (typeof document !== "undefined") document.documentElement.dataset.theme = this.resolved;
  }
}

export const theme = new ThemeStore();

// Apply before the first paint and follow the system while "system" is selected.
theme.apply();
media?.addEventListener("change", () => {
  if (theme.pref === "system") theme.apply();
});
