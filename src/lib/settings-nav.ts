// Navigation state for the settings window: categories, last opened one (kept for the session)
// and keyboard movement through the list. Pure UI, never stored.
export const SETTINGS_GROUPS = [
  { id: "mail", categories: ["accounts", "signatures", "composing", "rules", "notifications"] },
  { id: "app", categories: ["general", "appearance", "reading"] },
  { id: "system", categories: ["privacy", "about"] },
] as const;
export type SettingsGroup = (typeof SETTINGS_GROUPS)[number]["id"];
export type SettingsCategory = (typeof SETTINGS_GROUPS)[number]["categories"][number];
/** Every category in the order the list shows them. */
export const SETTINGS_CATEGORIES: readonly SettingsCategory[] = SETTINGS_GROUPS.flatMap((group) => [...group.categories]);

export const DEFAULT_CATEGORY: SettingsCategory = "general";

let last: SettingsCategory = DEFAULT_CATEGORY;
const categoryListeners = new Set<(category: SettingsCategory) => void>();
let focusUpdatePending = false;

export function isSettingsCategory(value: unknown): value is SettingsCategory {
  return typeof value === "string" && (SETTINGS_CATEGORIES as readonly string[]).includes(value);
}

/** Category the dialog should show when it opens. */
export function getLastCategory(): SettingsCategory {
  return last;
}

/** Remember a category; unknown values are ignored. Also used to open Settings at a given category. */
export function setLastCategory(value: unknown): SettingsCategory {
  if (isSettingsCategory(value)) {
    last = value;
    for (const listener of categoryListeners) listener(last);
  }
  return last;
}

export function subscribeCategory(listener: (category: SettingsCategory) => void): () => void {
  categoryListeners.add(listener);
  return () => { categoryListeners.delete(listener); };
}

export function requestUpdateFocus(): void {
  focusUpdatePending = true;
}

export function consumeUpdateFocus(): boolean {
  const pending = focusUpdatePending;
  focusUpdatePending = false;
  return pending;
}

/** Next category for a navigation key, or null when the key does not move. Wraps around. */
export function moveCategory(current: SettingsCategory, key: string): SettingsCategory | null {
  const n = SETTINGS_CATEGORIES.length;
  const i = SETTINGS_CATEGORIES.indexOf(current);
  if (key === "ArrowDown" || key === "ArrowRight") return SETTINGS_CATEGORIES[(i + 1) % n];
  if (key === "ArrowUp" || key === "ArrowLeft") return SETTINGS_CATEGORIES[(i + n - 1) % n];
  if (key === "Home") return SETTINGS_CATEGORIES[0];
  if (key === "End") return SETTINGS_CATEGORIES[n - 1];
  return null;
}
