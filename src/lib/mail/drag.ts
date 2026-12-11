// Dragging messages onto sidebar folders (pointer-driven). The gesture holds the REFS of what was
// pressed, taken at pointer-down; a drop only moves rows that still are those very messages.
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import type { MessageRef } from "../types";
import type { MailStore } from "../store.svelte";
import { isActionable, rowKey } from "./rows";

interface Held {
  key: number;
  ref: MessageRef;
  cached: boolean;
}

/** An armed or active pointer gesture. */
export interface Gesture {
  key: number;
  pointerId: number;
  x: number;
  y: number;
  dragging: boolean;
  /** What was pressed (the whole selection when the pressed row is part of it); empty when a row has no identity. */
  held: Held[];
}

export function beginPointerMove(s: MailStore, key: number, pointerId: number, x: number, y: number) {
  // Cached rows may start a drag too: the drop refreshes the list first (see endPointerMove).
  if (s.batchBusy || !s.find(key)) return;
  cancelGesture(s);
  const pressed = s.selectedRows.includes(key) ? [...s.selectedRows] : [key];
  const held: Held[] = [];
  for (const k of pressed) {
    const m = s.find(k);
    if (!m?.ref) {
      held.length = 0;
      break;
    }
    held.push({ key: k, ref: m.ref, cached: !!m.cached });
  }
  s.gesture = { key, pointerId, x, y, dragging: false, held };
}

/** Cancels an armed or active gesture when the new list does not hold every pressed row. */
export function checkGesture(s: MailStore, kept: Set<number>) {
  const gesture = s.gesture;
  if (gesture && (!gesture.held.length || !gesture.held.every((h) => kept.has(h.key)))) cancelGesture(s);
}

export function updatePointerMove(s: MailStore, pointerId: number, x: number, y: number): boolean {
  const gesture = s.gesture;
  if (!gesture || gesture.pointerId !== pointerId) return false;
  if (!gesture.dragging && Math.hypot(x - gesture.x, y - gesture.y) >= 6) {
    // The rows must still be the messages that were pressed, else nothing is dragged.
    if (!gesture.held.length || !gesture.held.every((h) => s.find(h.key))) {
      cancelGesture(s);
      return false;
    }
    if (!s.selectedRows.includes(gesture.key)) s.selectRow(gesture.key, false, false);
    s.dragRows = gesture.held.map((h) => h.key);
    gesture.dragging = true;
  }
  return gesture.dragging;
}

export function cancelGesture(s: MailStore, pointerId?: number) {
  if (pointerId !== undefined && s.gesture?.pointerId !== pointerId) return;
  s.gesture = null;
  s.dragRows = [];
  s.dragHover = null;
}

/** Every dragged row comes from this folder: dropping there would move nothing. */
function sourceIs(s: MailStore, target: { accountId: string; folder: string }) {
  const held = s.gesture?.held ?? [];
  return held.length > 0 && held.every((h) => h.ref.accountId === target.accountId && h.ref.folder === target.folder);
}

/** Highlights the folder under the cursor when it can accept the drag. */
export function updateDragHover(s: MailStore, target: { accountId: string; folder: string } | null) {
  const valid = !!target && s.dragRows.length > 0 && !!s.folders[target.accountId]?.some((f) => f.selectable && f.path === target.folder) && !sourceIs(s, target);
  const next = valid ? target : null;
  if (next?.accountId !== s.dragHover?.accountId || next?.folder !== s.dragHover?.folder) s.dragHover = next;
}

export async function endPointerMove(s: MailStore, pointerId: number, target: { accountId: string; folder: string } | null) {
  const gesture = s.gesture;
  if (!gesture || gesture.pointerId !== pointerId) return;
  const held = gesture.held;
  cancelGesture(s, pointerId);
  if (!gesture.dragging || !target || s.batchBusy || !held.length) return;
  if (!s.folders[target.accountId]?.some((folder) => folder.selectable && folder.path === target.folder)) return;
  if (held.every((h) => h.ref.accountId === target.accountId && h.ref.folder === target.folder)) return;
  if (held.some((h) => h.cached)) {
    // Header-index rows: their identity is only trusted once the server list confirms the same generation.
    await s.loadList();
    if (s.displayOnly) {
      toasts.error(tr("The folder could not be synced, so the messages were not moved. Try again when you are online.", "No se pudo sincronizar la carpeta, así que no se movieron los mensajes. Inténtalo de nuevo con conexión."));
      return;
    }
  }
  // What is on screen now must still hold every pressed message (same ref), live.
  const rows = held.map((h) => s.find(h.key));
  if (!rows.every((m) => isActionable(m))) {
    toasts.error(tr("The list changed before the messages were dropped, so nothing was moved.", "La lista cambió antes de soltar los mensajes, así que no se movió nada."));
    return;
  }
  await s.moveSelected(target.accountId, target.folder, rows.map((m) => rowKey(m!)));
}
