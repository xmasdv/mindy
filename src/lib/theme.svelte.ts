// Theme preference (S12). A UI preference in localStorage, never mail data (S4).
import {
  loadDarkMessages,
  loadThemePref,
  resolveTheme,
  saveDarkMessages,
  saveThemePref,
  type Resolved,
  type ThemePref,
} from "./themes";

export type { ThemePref } from "./themes";

const media = typeof window !== "undefined" && window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;
const storage = () => (typeof localStorage !== "undefined" ? localStorage : null);

class ThemeStore {
  pref = $state<ThemePref>(loadThemePref(storage()));
  darkMessages = $state<boolean>(loadDarkMessages(storage()));
  private systemDark = $state<boolean>(media?.matches ?? false);

  get resolved(): Resolved {
    return resolveTheme(this.pref, this.systemDark);
  }

  set(pref: ThemePref) {
    this.pref = pref;
    saveThemePref(storage(), pref);
    this.apply();
  }

  setDarkMessages(enabled: boolean) {
    this.darkMessages = enabled;
    saveDarkMessages(storage(), enabled);
  }

  onSystemChange(dark: boolean) {
    this.systemDark = dark;
    if (this.pref === "system") this.apply();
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
media?.addEventListener("change", (event) => {
  theme.onSystemChange(event.matches);
});
