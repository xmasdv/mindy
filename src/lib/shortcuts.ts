// Keyboard shortcuts (S8): one key map and one pure matcher. The page wires the
// matched id to store actions; nothing here touches the DOM.

export type ShortcutId =
  | "newMessage"
  | "reply"
  | "replyAll"
  | "forward"
  | "search"
  | "send"
  | "closeDialog"
  | "toggleRead"
  | "toggleStar"
  | "delete"
  | "refresh"
  | "next"
  | "previous"
  | "open"
  | "help";

export type ShortcutGroup = "Messages" | "Navigation" | "Composer" | "General";

/** One key combination. `key` is compared case-insensitively. */
export interface KeyCombo {
  key: string;
  /** Ctrl (or Cmd on macOS) must be held; without it no modifier may be held. */
  ctrl?: boolean;
  shift?: boolean;
}

export interface Shortcut {
  id: ShortcutId;
  label: string;
  group: ShortcutGroup;
  combos: KeyCombo[];
  /** Human-readable key names for the help overlay, one entry per combo. */
  display: string[];
  /** Handled by the composer or dialog itself, not by the page. */
  local?: boolean;
}

export const SHORTCUTS: readonly Shortcut[] = [
  { id: "newMessage", label: "New message", group: "Messages", combos: [{ key: "n", ctrl: true }, { key: "m", ctrl: true }], display: ["Ctrl+N", "Ctrl+M"] },
  { id: "reply", label: "Reply", group: "Messages", combos: [{ key: "r", ctrl: true }], display: ["Ctrl+R"] },
  { id: "replyAll", label: "Reply all", group: "Messages", combos: [{ key: "r", ctrl: true, shift: true }], display: ["Ctrl+Shift+R"] },
  { id: "forward", label: "Forward", group: "Messages", combos: [{ key: "l", ctrl: true }], display: ["Ctrl+L"] },
  { id: "toggleRead", label: "Mark as read / unread", group: "Messages", combos: [{ key: "m" }], display: ["M"] },
  { id: "toggleStar", label: "Star / unstar", group: "Messages", combos: [{ key: "s" }], display: ["S"] },
  { id: "delete", label: "Delete", group: "Messages", combos: [{ key: "Delete" }], display: ["Delete"] },
  { id: "next", label: "Next message", group: "Navigation", combos: [{ key: "ArrowDown" }, { key: "j" }], display: ["↓", "J"] },
  { id: "previous", label: "Previous message", group: "Navigation", combos: [{ key: "ArrowUp" }, { key: "k" }], display: ["↑", "K"] },
  { id: "open", label: "Open message", group: "Navigation", combos: [{ key: "Enter" }], display: ["Enter"] },
  { id: "search", label: "Search", group: "Navigation", combos: [{ key: "k", ctrl: true }, { key: "f", ctrl: true }, { key: "/" }], display: ["Ctrl+K", "Ctrl+F", "/"] },
  { id: "refresh", label: "Get messages", group: "Navigation", combos: [{ key: "F5" }, { key: "t", ctrl: true }], display: ["F5", "Ctrl+T"] },
  { id: "send", label: "Send message", group: "Composer", combos: [{ key: "Enter", ctrl: true }], display: ["Ctrl+Enter"], local: true },
  { id: "closeDialog", label: "Close message, composer, or dialog", group: "General", combos: [{ key: "Escape" }], display: ["Esc"] },
  { id: "help", label: "Keyboard shortcuts", group: "General", combos: [{ key: "/", ctrl: true }, { key: "?", shift: true }], display: ["Ctrl+/", "?"] },
];

/** The parts of a KeyboardEvent the matcher reads. */
export interface KeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

export interface ShortcutContext {
  /** Focus is in an input, textarea, select, or contenteditable element. */
  typing: boolean;
  /** The composer or any dialog is open. */
  modalOpen: boolean;
}

export interface ShortcutMatch {
  id: ShortcutId;
  /** Always true: the key must not reach the WebView (reload, find, new window…). */
  preventDefault: true;
  /** Whether the page should perform the action now. */
  run: boolean;
}

function comboMatches(combo: KeyCombo, event: KeyLike): boolean {
  if (event.altKey) return false;
  const ctrl = event.ctrlKey || event.metaKey;
  if (!!combo.ctrl !== ctrl) return false;
  // "?" and other shifted symbols arrive with shift held; letters and F-keys
  // must match the combo's shift flag exactly.
  const shiftOptional = combo.key.length === 1 && !/[a-z0-9]/i.test(combo.key);
  if (!shiftOptional && !!combo.shift !== event.shiftKey) return false;
  return combo.key.toLowerCase() === event.key.toLowerCase();
}

/**
 * Finds the shortcut for a key event, or null.
 *
 * Ctrl shortcuts always report `preventDefault` so WebView2 defaults (Ctrl+R
 * reload, Ctrl+F find, Ctrl+N new window) never run, but only `run` outside
 * dialogs. Single-key shortcuts never fire while typing or with a dialog open.
 * Escape and Ctrl+Enter belong to the dialogs/composer (`run` is false for them).
 */
export function matchShortcut(event: KeyLike, context: ShortcutContext): ShortcutMatch | null {
  for (const shortcut of SHORTCUTS) {
    const combo = shortcut.combos.find((c) => comboMatches(c, event));
    if (!combo) continue;
    const modified = !!combo.ctrl || /^F\d+$/.test(combo.key);
    let run = modified ? !context.modalOpen : !context.typing && !context.modalOpen;
    if (shortcut.local) run = false;
    if (shortcut.id === "closeDialog") run = !context.modalOpen && !context.typing;
    return { id: shortcut.id, preventDefault: true, run };
  }
  return null;
}
