// Open/closed state of app-level dialogs.
class UiStore {
  settingsOpen = $state(false);
  shortcutsOpen = $state(false);
}

export const ui = new UiStore();
