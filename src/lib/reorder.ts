// Reordering a short list by dragging its rows, built on the shared pointer-drag primitive
// (pointer-drag.ts, the same one the message list uses). The menu's "Move up / Move down" stay as the
// keyboard path; this is the pointer path. The caller owns the order: `onmove(from, to)` asks for a new one.
import { movePress, press } from "./pointer-drag";

export interface ReorderHooks {
  /** The row index the pointer is over while dragging, or null when it left the list or the drag ended. */
  onover: (index: number | null) => void;
  /** The dragged row was released over another row. */
  onmove: (from: number, to: number) => void;
}

/** Index of the item whose vertical span contains `y`, clamped to the first/last item; -1 for no items. */
export function indexAtY(y: number, spans: { top: number; bottom: number }[]): number {
  if (!spans.length) return -1;
  const i = spans.findIndex((s) => y < s.bottom);
  return i < 0 ? spans.length - 1 : i;
}

/** The elements of the list that can be dropped on, in order. */
const itemsOf = (container: HTMLElement) => [...container.querySelectorAll<HTMLElement>(":scope > [data-reorder-item]")];

/**
 * Call from `onpointerdown` of a row. Presses on buttons and fields are ignored. While the pointer is down,
 * window listeners follow it; Escape or a pointer cancel ends the gesture without moving anything.
 * Returns whether a gesture was armed.
 */
export function startReorder(event: PointerEvent, from: number, container: HTMLElement, hooks: ReorderHooks): boolean {
  if (event.button !== 0 || !event.isPrimary || (event.target as Element).closest("button, input, select, textarea, a, [role=switch]")) return false;
  const gesture = press(event.pointerId, event.clientX, event.clientY);
  let over: number | null = null;

  const at = (y: number) => indexAtY(y, itemsOf(container).map((el) => el.getBoundingClientRect()));
  const finish = (move: boolean) => {
    window.removeEventListener("pointermove", onmove);
    window.removeEventListener("pointerup", onup);
    window.removeEventListener("pointercancel", oncancel);
    window.removeEventListener("keydown", onkey, true);
    const target = over;
    over = null;
    hooks.onover(null);
    if (move && gesture.dragging && target !== null && target !== from) hooks.onmove(from, target);
  };
  const onmove = (e: PointerEvent) => {
    const state = movePress(gesture, e.pointerId, e.clientX, e.clientY);
    if (state === "ignored" || state === "armed") return;
    gesture.dragging = true;
    over = at(e.clientY);
    hooks.onover(over);
  };
  const onup = (e: PointerEvent) => {
    if (e.pointerId === gesture.pointerId) finish(true);
  };
  const oncancel = (e: PointerEvent) => {
    if (e.pointerId === gesture.pointerId) finish(false);
  };
  const onkey = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    e.stopPropagation();
    finish(false);
  };
  window.addEventListener("pointermove", onmove);
  window.addEventListener("pointerup", onup);
  window.addEventListener("pointercancel", oncancel);
  window.addEventListener("keydown", onkey, true);
  return true;
}
