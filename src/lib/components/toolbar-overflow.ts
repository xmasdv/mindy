// Reader toolbars (Reader, MessageWindow): which actions fit the measured bar width, and the "···" menu
// for the rest. Actions are listed in priority order: the first one is the last to fold.
import type { MenuItem } from "./Menu.svelte";

export interface ToolbarAction {
  id: string;
  /** Accessible name and menu text. */
  label: string;
  /** Tooltip when it differs from the label. */
  title?: string;
  /** Menu text when folded, when it differs from the label. */
  menuLabel?: string;
  icon: string;
  /** Text shown beside the icon while the bar is wide (hidden by a container query when narrow). */
  labelled?: boolean;
  disabled?: boolean;
  danger?: boolean;
  /** Highlighted state (e.g. a flagged message). */
  active?: boolean;
  /** Toggle state: sets aria-pressed and the active highlight. */
  pressed?: boolean;
  /** Icon fill (e.g. a filled star when flagged). */
  filled?: boolean;
  /** Runs the action on click. */
  run?: () => void;
  /** Opens a menu on click instead of running (mark, move). */
  open?: (event: MouseEvent) => void;
  /** Submenu shown when this action is folded into "···". */
  submenu?: MenuItem[];
  /** A divider between groups; it has no button. */
  separator?: boolean;
}

/** Pixels reserved for the "···" button (icon + padding) plus its flex gap. */
export const MORE_BUTTON_WIDTH = 39;
/** Pixels for a divider: 1px line, 12px of margin, plus its flex gap. */
export const SEPARATOR_WIDTH = 15;
/** Used for an action that has never been measured (an icon-only button plus its gap). */
export const DEFAULT_BUTTON_WIDTH = 39;

export interface ToolbarLayout {
  /** The actions (and dividers) that stay on the bar, in order. */
  visible: ToolbarAction[];
  /** The actions moved into "···", in priority order. */
  folded: ToolbarAction[];
}

/**
 * Keeps the longest priority prefix of `actions` that fits `budget` px; the rest fold into "···".
 * "···" is reserved only when something folds. A divider with no visible action after it is dropped.
 * `widths` maps an action id to its measured width (defaults for unknown ids). `Infinity` means unmeasured: show all.
 */
export function fitToolbar(actions: ToolbarAction[], widths: Record<string, number>, budget: number): ToolbarLayout {
  const widthOf = (a: ToolbarAction) => (a.separator ? SEPARATOR_WIDTH : (widths[a.id] ?? DEFAULT_BUTTON_WIDTH));
  const total = actions.reduce((sum, a) => sum + widthOf(a), 0);
  let keep = actions.length;
  if (total > budget) {
    keep = 0;
    let used = MORE_BUTTON_WIDTH;
    for (let i = 0; i < actions.length; i++) {
      used += widthOf(actions[i]!);
      if (used > budget) break;
      keep = i + 1;
    }
  }
  const shown = actions.slice(0, keep);
  const visible = shown.filter((a, i) => !a.separator || (i + 1 < shown.length && !shown[i + 1]!.separator));
  const folded = actions.slice(keep).filter((a) => !a.separator);
  return { visible, folded };
}

/** The "···" menu entries for folded actions, keeping their priority order. */
export function menuItemsFor(folded: ToolbarAction[]): MenuItem[] {
  return folded.map((a): MenuItem =>
    a.submenu
      ? { label: a.menuLabel ?? a.label, icon: a.icon, disabled: a.disabled, submenu: a.submenu }
      : { label: a.menuLabel ?? a.label, icon: a.icon, disabled: a.disabled, danger: a.danger, run: a.run },
  );
}

/** Gap between toolbar children (the bar's flex gap). */
const GAP = 2;

/**
 * Reads the bar's free width and the rendered action widths. Elements marked `data-action` are measured,
 * `data-divider` and `data-more` have fixed widths, `data-grow` only takes its gap, and everything else is fixed chrome.
 */
export function measureToolbar(bar: HTMLElement): { budget: number; widths: Record<string, number> } {
  // A missing or non-pixel value reads as 0, so the budget is always a finite number.
  const px = (value: string) => parseFloat(value) || 0;
  const style = getComputedStyle(bar);
  const padding = px(style.paddingLeft) + px(style.paddingRight);
  const widths: Record<string, number> = {};
  let chrome = 0;
  for (const child of Array.from(bar.children) as HTMLElement[]) {
    const id = child.dataset.action;
    if (id !== undefined) {
      widths[id] = child.offsetWidth + GAP;
    } else if ("divider" in child.dataset || "more" in child.dataset) {
      // Fixed width; accounted for by the layout.
    } else if ("grow" in child.dataset) {
      chrome += GAP;
    } else {
      const cs = getComputedStyle(child);
      chrome += child.offsetWidth + px(cs.marginLeft) + px(cs.marginRight) + GAP;
    }
  }
  return { budget: bar.clientWidth - padding - chrome, widths };
}
