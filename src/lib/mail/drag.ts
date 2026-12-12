// Dragging messages onto sidebar folders (pointer-driven; the press/threshold logic is the shared
// primitive in pointer-drag.ts). The gesture holds the ROW IDS (refs) of what was pressed, taken at
// pointer-down; a drop only moves rows that still are those very messages.
import { movePress, press, type Press } from "../pointer-drag";
import type { AccountsStore } from "../stores/accounts.svelte";
import type { ListStore } from "../stores/list.svelte";
import type { SelectionStore } from "../stores/selection.svelte";
import type { UiStore } from "../stores/ui.svelte";
import { hasGeneration, rowAccountId, rowFolderName } from "./rows";

/** The gesture lives in the UI store: what the helpers that clear or check it need. */
export interface GestureContext {
  readonly ui: UiStore;
}

/** What the drag flow reads and changes: the rows, the selection, the folders it drops into, and the row actions. */
export interface DragContext extends GestureContext {
  readonly accounts: AccountsStore;
  readonly list: ListStore;
  readonly selection: SelectionStore;
  selectRow(key: string, toggle: boolean, range: boolean): void;
  moveSelected(accountId: string, target: string, keys: string[]): Promise<void>;
}

interface Held {
  id: string;
  accountId: string;
  folder: string;
}

/** An armed or active pointer gesture. */
export interface Gesture extends Press {
  /** The pressed row. */
  id: string;
  /** What was pressed (the whole selection when the pressed row is part of it); empty when a row has no known generation. */
  held: Held[];
}

export function beginPointerMove(s: DragContext, id: string, pointerId: number, x: number, y: number) {
  // Header-index rows may start a drag too: the drop syncs the list first (see actions.syncFirst).
  if (s.selection.batchBusy || !s.list.find(id)) return;
  cancelGesture(s);
  const pressed = s.selection.selected.has(id) ? [...s.selection.selected] : [id];
  const held: Held[] = [];
  for (const rowId of pressed) {
    const row = s.list.find(rowId);
    if (!row || !hasGeneration(row)) {
      held.length = 0;
      break;
    }
    held.push({ id: rowId, accountId: rowAccountId(row), folder: rowFolderName(row) });
  }
  s.ui.gesture = { ...press(pointerId, x, y), id, held };
}

/** Cancels an armed or active gesture when the new list does not hold every pressed row. */
export function checkGesture(s: GestureContext, kept: Set<string>) {
  const gesture = s.ui.gesture;
  if (gesture && (!gesture.held.length || !gesture.held.every((h) => kept.has(h.id)))) cancelGesture(s);
}

export function updatePointerMove(s: DragContext, pointerId: number, x: number, y: number): boolean {
  const gesture = s.ui.gesture;
  if (!gesture) return false;
  const state = movePress(gesture, pointerId, x, y);
  if (state === "ignored" || state === "armed") return false;
  if (state === "started") {
    // The rows must still be the messages that were pressed, else nothing is dragged.
    if (!gesture.held.length || !gesture.held.every((h) => s.list.find(h.id))) {
      cancelGesture(s);
      return false;
    }
    if (!s.selection.selected.has(gesture.id)) s.selectRow(gesture.id, false, false);
    s.ui.dragRows = gesture.held.map((h) => h.id);
    gesture.dragging = true;
  }
  return true;
}

export function cancelGesture(s: GestureContext, pointerId?: number) {
  if (pointerId !== undefined && s.ui.gesture?.pointerId !== pointerId) return;
  s.ui.gesture = null;
  s.ui.dragRows = [];
  s.ui.dragHover = null;
}

/** Every dragged row comes from this folder: dropping there would move nothing. */
function sourceIs(s: DragContext, target: { accountId: string; folder: string }) {
  const held = s.ui.gesture?.held ?? [];
  return held.length > 0 && held.every((h) => h.accountId === target.accountId && h.folder === target.folder);
}

/** Highlights the folder under the cursor when it can accept the drag. */
export function updateDragHover(s: DragContext, target: { accountId: string; folder: string } | null) {
  const valid = !!target && s.ui.dragRows.length > 0 && !!s.accounts.folders[target.accountId]?.some((f) => f.selectable && f.path === target.folder) && !sourceIs(s, target);
  const next = valid ? target : null;
  if (next?.accountId !== s.ui.dragHover?.accountId || next?.folder !== s.ui.dragHover?.folder) s.ui.dragHover = next;
}

export async function endPointerMove(s: DragContext, pointerId: number, target: { accountId: string; folder: string } | null) {
  const gesture = s.ui.gesture;
  if (!gesture || gesture.pointerId !== pointerId) return;
  const held = gesture.held;
  cancelGesture(s, pointerId);
  if (!gesture.dragging || !target || s.selection.batchBusy || !held.length) return;
  if (!s.accounts.folders[target.accountId]?.some((folder) => folder.selectable && folder.path === target.folder)) return;
  if (held.every((h) => h.accountId === target.accountId && h.folder === target.folder)) return;
  // moveRows resolves the pressed row ids to live refs (syncing the list first for header-index rows).
  await s.moveSelected(target.accountId, target.folder, held.map((h) => h.id));
}
