// Theme preference (S12). A UI preference in localStorage, never mail data (S4).
import { api } from "./api";
import {
  loadDarkMessages,
  loadThemePref,
  resolveTheme,
  saveDarkMessages,
  saveThemePref,
  themeFollowsSystem,
  type Resolved,
  type ThemePref,
} from "./themes";

export type { ThemePref } from "./themes";

const media = typeof window !== "undefined" && window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;
const reducedTransparencyMedia =
  typeof window !== "undefined" && window.matchMedia ? window.matchMedia("(prefers-reduced-transparency: reduce)") : null;
const storage = () => (typeof localStorage !== "undefined" ? localStorage : null);

class ThemeStore {
  pref = $state<ThemePref>(loadThemePref(storage()));
  darkMessages = $state<boolean>(loadDarkMessages(storage()));
  private systemDark = $state<boolean>(media?.matches ?? false);
  private backdropToken = 0;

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
    if (themeFollowsSystem(this.pref)) this.apply();
  }

  apply() {
    if (typeof document === "undefined") return;
    const { scheme, palette } = this.resolved;
    // data-theme carries the scheme (light|dark); data-palette selects the registry entry.
    document.documentElement.dataset.theme = scheme;
    document.documentElement.dataset.palette = palette;
    const reducedTransparency = reducedTransparencyMedia?.matches ?? false;
    const wantTranslucent = palette === "cristal" && !reducedTransparency;
    const token = ++this.backdropToken;
    if (!wantTranslucent) {
      document.documentElement.dataset.backdrop = "solid";
    }
    void api
      .setWindowBackdrop(wantTranslucent, scheme === "dark")
      .then((active) => {
        if (token !== this.backdropToken || typeof document === "undefined") return;
        document.documentElement.dataset.backdrop = wantTranslucent && active ? "translucent" : "solid";
      })
      .catch(() => {
        if (token !== this.backdropToken || typeof document === "undefined") return;
        document.documentElement.dataset.backdrop = "solid";
      });
  }
}

export const theme = new ThemeStore();

// Apply before the first paint and follow the system while a system-following theme is selected.
theme.apply();
media?.addEventListener("change", (event) => {
  theme.onSystemChange(event.matches);
});
reducedTransparencyMedia?.addEventListener("change", () => {
  if (theme.resolved.palette === "cristal") theme.apply();
});
