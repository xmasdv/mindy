// Keyboard shortcut preset (Mindy / Outlook / Gmail). A UI preference in localStorage, never mail data.
import { parsePreset, type ShortcutPreset } from "./shortcuts";

const KEY = "mindy.ui.keyboard";

function load(): ShortcutPreset {
  try {
    return parsePreset(localStorage.getItem(KEY));
  } catch {
    return "mindy";
  }
}

class KeyboardStore {
  preset = $state<ShortcutPreset>(load());

  set(preset: ShortcutPreset) {
    this.preset = preset;
    try {
      localStorage.setItem(KEY, preset);
    } catch {
      /* storage unavailable */
    }
  }
}

export const keyboard = new KeyboardStore();
