// Only the UI language preference is stored; no mail data is persisted here.
import { invoke } from "@tauri-apps/api/core";

const desktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
type Locale = "en" | "es-419";
const KEY = "mindy.ui.locale";

function load(): Locale {
  if (desktop) return "es-419";
  try {
    return localStorage.getItem(KEY) === "en" ? "en" : "es-419";
  } catch {
    return "es-419";
  }
}

class LocaleStore {
  value = $state<Locale>(load());
}
const locale = new LocaleStore();
let revision = 0;
let writes: Promise<void> = Promise.resolve();

function apply() {
  if (typeof document !== "undefined") document.documentElement.lang = locale.value;
}

export function currentLocale(): Locale {
  return locale.value;
}

export function tr(en: string, es: string): string {
  return locale.value === "en" ? en : es;
}

export function setLocale(value: Locale): void {
  revision++;
  locale.value = value;
  if (desktop) {
    // Serialize writes so rapid changes cannot persist out of order.
    writes = writes.then(() => invoke<void>("set_language", { locale: value })).catch(() => {});
  } else {
    try {
      localStorage.setItem(KEY, value);
    } catch {
      // Storage may be disabled; keep the in-memory preference.
    }
  }
  apply();
}

apply();
if (desktop) {
  const requestedAt = revision;
  void invoke<unknown>("read_language").then((value) => {
    if (revision !== requestedAt) return;
    locale.value = value === "en" ? "en" : "es-419";
    apply();
  }).catch(() => { /* Keep the default when native settings are unavailable. */ });
}
