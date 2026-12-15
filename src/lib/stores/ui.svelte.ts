// Open dialog, menu and prompt state for the mail view, held in one place. Each field is the single
// source of truth for whether its surface is shown; components read it and call the methods here or
// in the mail modules to change it.
import type { PendingDelete } from "../mail/actions";
import type { Gesture } from "../mail/drag";
import type { SpecialRole } from "../types";

export interface Location {
  accountId: string;
  folder: string;
}

/** The row context menu: where it opened (null anchors it to its first row, as the keyboard does) and the rows it acts on. */
export interface RowMenu {
  at: { x: number; y: number } | null;
  rows: string[];
}

/** The "Special folders" dialog: opened by the user, or to ask for a role an action needs. */
export interface SpecialDialog {
  accountId: string;
  focus: SpecialRole | null;
  asking: boolean;
  resolve: ((saved: boolean) => void) | null;
}

export class UiStore {
  addAccountOpen = $state(false);
  addAccountReturnToSettings = $state(false);
  /** The list cursor was last moved from the keyboard: its focus ring shows until the pointer is used. */
  keyboardCursor = $state(false);
  /** Closed when any of its rows leaves the list. */
  menu = $state<RowMenu | null>(null);
  /** The "delete permanently" prompt: the exact refs (grouped by folder generation). Dropped when any leaves the list. */
  pending = $state<PendingDelete | null>(null);
  specialDialog = $state<SpecialDialog | null>(null);
  /** Pointer drag: the rows being dragged (keys) and the folder under the cursor. */
  dragRows = $state<string[]>([]);
  dragHover = $state<Location | null>(null);
  /** The armed or active pointer gesture (refs). Read by key handlers, not by the template, so it is not reactive. */
  gesture: Gesture | null = null;

  /** A pointer is down on a row (armed or already dragging). */
  get pointerArmed() {
    return this.gesture !== null;
  }

  openAddAccount(options?: { returnToSettings?: boolean }) {
    this.addAccountReturnToSettings = options?.returnToSettings ?? false;
    this.addAccountOpen = true;
  }

  closeAddAccount() {
    this.addAccountOpen = false;
    const shouldReturn = this.addAccountReturnToSettings;
    this.addAccountReturnToSettings = false;
    return shouldReturn;
  }

  /** Closes the row menu and the delete prompt when any row they act on is no longer in the list. */
  dropMissingRows(kept: ReadonlySet<string>) {
    if (this.menu && !this.menu.rows.every((key) => kept.has(key))) this.menu = null;
    if (this.pending && !this.pending.groups.every((g) => g.keys.every((key) => kept.has(key)))) this.pending = null;
  }

  /** Opens the special-folders dialog, cancelling a pending role question first. */
  openSpecialDialog(dialog: SpecialDialog) {
    this.closeSpecialDialog(false);
    this.specialDialog = dialog;
  }

  closeSpecialDialog(saved: boolean) {
    const dialog = this.specialDialog;
    this.specialDialog = null;
    dialog?.resolve?.(saved);
  }
}
