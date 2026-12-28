import type { RuleSeed } from "./rules";

// Open/closed state of app-level dialogs.
class UiStore {
  settingsOpen = $state(false);
  shortcutsOpen = $state(false);
  paletteOpen = $state(false);
  /** Set by "Create rule…" in the message menu; the quick rule dialog shows while it is set. */
  ruleSeed = $state<RuleSeed | null>(null);
}

export const ui = new UiStore();
