// Keyboard shortcuts (S8): key maps per preset and one pure matcher. The page wires the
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
  | "markRead"
  | "markUnread"
  | "toggleStar"
  | "delete"
  | "archive"
  | "move"
  | "undoMove"
  | "toggleSelect"
  | "refresh"
  | "next"
  | "previous"
  | "open"
  | "toggleSidebar"
  | "contacts"
  | "commandPalette"
  | "help"
  | "print";

/** Which key map is active: Mindy's own, or one that mimics Outlook or Gmail. */
export type ShortcutPreset = "mindy" | "outlook" | "gmail";
export const PRESETS: readonly ShortcutPreset[] = ["mindy", "outlook", "gmail"];

export function parsePreset(value: unknown): ShortcutPreset {
  return value === "outlook" || value === "gmail" ? value : "mindy";
}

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

type Def = [ShortcutId, string, ShortcutGroup, KeyCombo[], string[], boolean?];

const c = (key: string, mods: Partial<KeyCombo> = {}): KeyCombo => ({ key, ...mods });
const ctrl = { ctrl: true } as const;
const shift = { shift: true } as const;

const build = (defs: Def[]): readonly Shortcut[] =>
  defs.map(([id, label, group, combos, display, local]) => ({ id, label, group, combos, display, ...(local ? { local } : {}) }));

// Shared by every preset: arrows, Enter, refresh, composer send, Esc, undo and help.
const common = {
  undoMove: ["undoMove", "Undo last move or delete", "Messages", [c("z", ctrl)], ["Ctrl+Z"]] as Def,
  // Ctrl+P (Cmd+P on macOS) prints the open message; it never fires while typing or with a dialog open.
  print: ["print", "Print message", "Messages", [c("p", ctrl)], ["Ctrl+P"]] as Def,
  send: ["send", "Send message", "Composer", [c("Enter", ctrl)], ["Ctrl+Enter"], true] as Def,
  close: ["closeDialog", "Close message, composer, or dialog", "General", [c("Escape")], ["Esc"]] as Def,
  toggleSidebar: ["toggleSidebar", "Toggle sidebar", "General", [c("\\", ctrl)], ["Ctrl+\\"]] as Def,
  commandPalette: ["commandPalette", "Command palette", "General", [c("p", { ctrl: true, shift: true })], ["Ctrl+Shift+P"]] as Def,
  help: ["help", "Keyboard shortcuts", "General", [c("/", ctrl), c("?", shift)], ["Ctrl+/", "?"]] as Def,
};

export const SHORTCUTS: readonly Shortcut[] = build([
  ["newMessage", "New message", "Messages", [c("n", ctrl), c("m", ctrl)], ["Ctrl+N", "Ctrl+M"]],
  ["reply", "Reply", "Messages", [c("r", ctrl)], ["Ctrl+R"]],
  ["replyAll", "Reply all", "Messages", [c("r", { ctrl: true, shift: true })], ["Ctrl+Shift+R"]],
  ["forward", "Forward", "Messages", [c("l", ctrl)], ["Ctrl+L"]],
  ["toggleRead", "Mark as read / unread", "Messages", [c("m")], ["M"]],
  ["toggleStar", "Star / unstar", "Messages", [c("s")], ["S"]],
  ["archive", "Archive", "Messages", [c("e")], ["E"]],
  ["delete", "Delete", "Messages", [c("Delete")], ["Delete"]],
  common.undoMove,
  common.print,
  ["next", "Next message", "Navigation", [c("ArrowDown"), c("j")], ["↓", "J"]],
  ["previous", "Previous message", "Navigation", [c("ArrowUp"), c("k")], ["↑", "K"]],
  ["open", "Open message", "Navigation", [c("Enter")], ["Enter"]],
  ["search", "Search", "Navigation", [c("f", ctrl), c("/")], ["Ctrl+F", "/"]],
  ["contacts", "Open contacts", "Navigation", [c("k", ctrl)], ["Ctrl+K"]],
  ["refresh", "Get messages", "Navigation", [c("F5"), c("t", ctrl)], ["F5", "Ctrl+T"]],
  common.send,
  common.close,
  common.toggleSidebar,
  common.commandPalette,
  common.help,
]);

const OUTLOOK: readonly Shortcut[] = build([
  ["newMessage", "New message", "Messages", [c("n", ctrl)], ["Ctrl+N"]],
  ["reply", "Reply", "Messages", [c("r", ctrl)], ["Ctrl+R"]],
  ["replyAll", "Reply all", "Messages", [c("r", { ctrl: true, shift: true })], ["Ctrl+Shift+R"]],
  ["forward", "Forward", "Messages", [c("f", ctrl)], ["Ctrl+F"]],
  ["markRead", "Mark as read", "Messages", [c("q", ctrl)], ["Ctrl+Q"]],
  ["markUnread", "Mark as unread", "Messages", [c("u", ctrl)], ["Ctrl+U"]],
  ["toggleStar", "Star / unstar", "Messages", [c("Insert")], ["Insert"]],
  ["delete", "Delete", "Messages", [c("Delete")], ["Delete"]],
  ["archive", "Archive", "Messages", [c("Backspace")], ["Backspace"]],
  ["move", "Move to…", "Messages", [c("v", { ctrl: true, shift: true })], ["Ctrl+Shift+V"]],
  common.undoMove,
  common.print,
  ["next", "Next message", "Navigation", [c("ArrowDown")], ["↓"]],
  ["previous", "Previous message", "Navigation", [c("ArrowUp")], ["↑"]],
  ["open", "Open message", "Navigation", [c("Enter")], ["Enter"]],
  ["search", "Search", "Navigation", [c("e", ctrl)], ["Ctrl+E"]],
  ["contacts", "Open contacts", "Navigation", [c("k", ctrl)], ["Ctrl+K"]],
  ["refresh", "Get messages", "Navigation", [c("F5"), c("F9")], ["F5", "F9"]],
  common.send,
  common.close,
  common.toggleSidebar,
  common.commandPalette,
  common.help,
]);

const GMAIL: readonly Shortcut[] = build([
  ["newMessage", "Compose", "Messages", [c("c")], ["C"]],
  ["reply", "Reply", "Messages", [c("r")], ["R"]],
  ["replyAll", "Reply all", "Messages", [c("a")], ["A"]],
  ["forward", "Forward", "Messages", [c("f")], ["F"]],
  ["archive", "Archive", "Messages", [c("e")], ["E"]],
  ["delete", "Delete", "Messages", [c("#"), c("Delete")], ["#", "Delete"]],
  ["toggleStar", "Star / unstar", "Messages", [c("s")], ["S"]],
  ["markRead", "Mark as read", "Messages", [c("i", shift)], ["Shift+I"]],
  ["markUnread", "Mark as unread", "Messages", [c("u", shift)], ["Shift+U"]],
  ["toggleSelect", "Select / unselect message", "Messages", [c("x")], ["X"]],
  common.undoMove,
  common.print,
  ["next", "Next message", "Navigation", [c("j"), c("ArrowDown")], ["J", "↓"]],
  ["previous", "Previous message", "Navigation", [c("k"), c("ArrowUp")], ["K", "↑"]],
  ["open", "Open message", "Navigation", [c("o"), c("Enter")], ["O", "Enter"]],
  ["search", "Search", "Navigation", [c("/")], ["/"]],
  ["contacts", "Open contacts", "Navigation", [c("k", ctrl)], ["Ctrl+K"]],
  ["refresh", "Get messages", "Navigation", [c("F5")], ["F5"]],
  common.send,
  common.close,
  common.toggleSidebar,
  common.commandPalette,
  common.help,
]);

const BY_PRESET: Record<ShortcutPreset, readonly Shortcut[]> = { mindy: SHORTCUTS, outlook: OUTLOOK, gmail: GMAIL };

export function shortcutsFor(preset: ShortcutPreset): readonly Shortcut[] {
  return BY_PRESET[preset];
}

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
  /** Only a composer is open (inline or modal) with no other non-composer dialog on top. */
  composerOnly?: boolean;
}

export interface ShortcutMatch {
  id: ShortcutId;
  /** True when the key must not reach the WebView (reload, find, new window…); false for Ctrl+Z inside editors so native text undo works. */
  preventDefault: boolean;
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
export function matchShortcut(event: KeyLike, context: ShortcutContext, preset: ShortcutPreset = "mindy"): ShortcutMatch | null {
  for (const shortcut of BY_PRESET[preset]) {
    const combo = shortcut.combos.find((c) => comboMatches(c, event));
    if (!combo) continue;
    const modified = !!combo.ctrl || /^F\d+$/.test(combo.key);
    let run = modified
      ? !context.modalOpen || (!!context.composerOnly && shortcut.id === "newMessage")
      : !context.typing && !context.modalOpen;
    if (shortcut.local) run = false;
    if (shortcut.id === "closeDialog") run = !context.modalOpen && !context.typing;
    if (shortcut.id === "print") {
      return { id: shortcut.id, preventDefault: true, run: !context.typing && !context.modalOpen };
    }
    if (shortcut.id === "undoMove") {
      run = !context.modalOpen && !context.typing;
      return { id: shortcut.id, preventDefault: run, run };
    }
    return { id: shortcut.id, preventDefault: true, run };
  }
  return null;
}

/** Ctrl keys the WebView would act on (reload, find, new window, address bar…) even when the preset leaves them unmapped. */
const RESERVED_CTRL = ["r", "f", "n", "t", "l"];

/**
 * True when no shortcut matched but the WebView's own default for this key
 * (Ctrl+R reload, Ctrl+F find, F5…) must still not run.
 */
export function blocksWebViewDefault(event: KeyLike): boolean {
  if (event.altKey) return false;
  if (event.ctrlKey || event.metaKey) return RESERVED_CTRL.includes(event.key.toLowerCase());
  return /^F5$/.test(event.key);
}
