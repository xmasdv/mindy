// Theme preference (S12). A UI preference in localStorage, never mail data (S4).
import { loadThemePref, resolveTheme, saveThemePref, type Resolved, type ThemePref } from "./themes";

export type { ThemePref } from "./themes";

const media = typeof window !== "undefined" && window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;
const storage = () => (typeof localStorage !== "undefined" ? localStorage : null);

class ThemeStore {
  pref = $state<ThemePref>(loadThemePref(storage()));

  get resolved(): Resolved {
    return resolveTheme(this.pref, media?.matches ?? false);
  }

  set(pref: ThemePref) {
    this.pref = pref;
    saveThemePref(storage(), pref);
    this.apply();
  }

  apply() {
    if (typeof document === "undefined") return;
    const { scheme, palette } = this.resolved;
    // data-theme carries the scheme (light|dark); data-palette selects the registry entry.
    document.documentElement.dataset.theme = scheme;
    document.documentElement.dataset.palette = palette;
  }
}

export const theme = new ThemeStore();

// Apply before the first paint and follow the system while "system" is selected.
theme.apply();
media?.addEventListener("change", () => {
  if (theme.pref === "system") theme.apply();
});
