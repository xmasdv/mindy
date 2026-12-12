// Reordering a short list by dragging its rows, built on the shared pointer-drag primitive
// (pointer-drag.ts, the same one the message list uses). The menu's "Move up / Move down" stay as the
// keyboard path; this is the pointer path. The caller owns the order: `onmove(from, to)` asks for a new one.
//
// While dragging, the row follows the pointer and the rows it passes slide one slot the other way, so the
// list always shows the order a release would give. The caller draws that with `shiftOf` (a translateY per
// row) and should apply the new order synchronously in `onmove`: the preview is cleared right after it, in
// the same call, so the rows never jump back to their old places before the new order is drawn.
import { movePress, press } from "./pointer-drag";

/** The drag being shown: the row `from` is `offset` px from its place and would land at `to`; `size` is its height. */
export interface DragPreview {
  from: number;
  to: number;
  offset: number;
  size: number;
}

export interface ReorderHooks {
  /** The current preview while dragging; null when the drag ends (released, cancelled or Escape). */
  onpreview: (preview: DragPreview | null) => void;
  /** The dragged row was released at a new place. Apply the new order synchronously here. */
  onmove: (from: number, to: number) => void;
}

interface Row {
  top: number;
  height: number;
}

/**
 * The place the dragged row takes. It passes a neighbour once its leading edge (the bottom going down, the top
 * going up) crosses that neighbour's middle, as in native lists: half a row of travel, not a whole one.
 */
export function targetIndex(from: number, offset: number, rows: Row[]): number {
  const middle = (row: Row) => row.top + row.height / 2;
  const top = rows[from].top + offset;
  const bottom = top + rows[from].height;
  let to = from;
  if (offset > 0) {
    for (let i = from + 1; i < rows.length && middle(rows[i]) < bottom; i++) to = i;
  } else if (offset < 0) {
    for (let i = from - 1; i >= 0 && middle(rows[i]) > top; i--) to = i;
  }
  return to;
}

/** The translateY of row `index` for a preview: the dragged row follows the pointer; the rows it passed make room. */
export function shiftOf(index: number, preview: DragPreview | null): number {
  if (!preview) return 0;
  const { from, to, offset, size } = preview;
  if (index === from) return offset;
  if (from < to && index > from && index <= to) return -size;
  if (to < from && index >= to && index < from) return size;
  return 0;
}

/** The elements of the list that can be dropped on, in order. */
const itemsOf = (container: HTMLElement) => [...container.querySelectorAll<HTMLElement>(":scope > [data-reorder-item]")];

/** The nearest ancestor that scrolls vertically, so a drag near its edge can scroll it. */
function scrollerOf(node: HTMLElement): HTMLElement | null {
  for (let el = node.parentElement; el; el = el.parentElement) {
    const overflow = getComputedStyle(el).overflowY;
    if ((overflow === "auto" || overflow === "scroll") && el.scrollHeight > el.clientHeight) return el;
  }
  return null;
}

/** How close to the scroller's top or bottom edge (px) the pointer starts scrolling it, and the most per frame. */
const EDGE = 48;
const MAX_STEP = 14;

/**
 * Call from `onpointerdown` of a row. Presses on buttons and fields are ignored. While the pointer is down,
 * window listeners follow it; Escape or a pointer cancel puts the row back without moving anything.
 * Returns whether a gesture was armed.
 */
export function startReorder(event: PointerEvent, from: number, container: HTMLElement, hooks: ReorderHooks): boolean {
  if (event.button !== 0 || !event.isPrimary || (event.target as Element).closest("button, input, select, textarea, a, [role=switch]")) return false;
  const gesture = press(event.pointerId, event.clientX, event.clientY);
  // Positions are taken relative to the list once, at the press, so scrolling during the drag keeps them right.
  const listTop = () => container.getBoundingClientRect().top;
  const origin = listTop();
  const rows: Row[] = itemsOf(container).map((el) => {
    const r = el.getBoundingClientRect();
    return { top: r.top - origin, height: r.height };
  });
  if (!rows[from]) return false;
  const startY = event.clientY - origin;
  const last = rows[rows.length - 1];
  const minOffset = -rows[from].top;
  const maxOffset = last.top + last.height - rows[from].height - rows[from].top;
  const scroller = scrollerOf(container);
  let pointerY = event.clientY;
  let preview: DragPreview | null = null;
  let frame = 0;

  const update = () => {
    const offset = Math.min(maxOffset, Math.max(minOffset, pointerY - listTop() - startY));
    preview = { from, to: targetIndex(from, offset, rows), offset, size: rows[from].height };
    hooks.onpreview(preview);
  };
  // Near the scroller's edge, scroll it every frame and keep the row under the pointer.
  const autoscroll = () => {
    frame = 0;
    if (!scroller || !preview) return;
    const bounds = scroller.getBoundingClientRect();
    const step = pointerY < bounds.top + EDGE ? -(bounds.top + EDGE - pointerY) : pointerY > bounds.bottom - EDGE ? pointerY - (bounds.bottom - EDGE) : 0;
    if (!step) return;
    const before = scroller.scrollTop;
    scroller.scrollTop += Math.max(-MAX_STEP, Math.min(MAX_STEP, step / 2));
    if (scroller.scrollTop === before) return;
    update();
    frame = requestAnimationFrame(autoscroll);
  };
  const finish = (move: boolean) => {
    window.removeEventListener("pointermove", onmove);
    window.removeEventListener("pointerup", onup);
    window.removeEventListener("pointercancel", oncancel);
    window.removeEventListener("keydown", onkey, true);
    if (frame) cancelAnimationFrame(frame);
    document.documentElement.style.removeProperty("cursor");
    const done = preview;
    preview = null;
    if (move && done && done.to !== from) hooks.onmove(from, done.to);
    if (done) hooks.onpreview(null);
  };
  const onmove = (e: PointerEvent) => {
    const state = movePress(gesture, e.pointerId, e.clientX, e.clientY);
    if (state === "ignored" || state === "armed") return;
    if (!gesture.dragging) {
      gesture.dragging = true;
      document.documentElement.style.cursor = "grabbing";
    }
    pointerY = e.clientY;
    update();
    if (!frame) frame = requestAnimationFrame(autoscroll);
  };
  const onup = (e: PointerEvent) => {
    if (e.pointerId === gesture.pointerId) finish(true);
  };
  const oncancel = (e: PointerEvent) => {
    if (e.pointerId === gesture.pointerId) finish(false);
  };
  const onkey = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    // Escape cancels the drag only: no dialog around the list may treat it as its own (a native <dialog>
    // closes on the key's default action, not on the event reaching it).
    e.preventDefault();
    e.stopPropagation();
    finish(false);
  };
  window.addEventListener("pointermove", onmove);
  window.addEventListener("pointerup", onup);
  window.addEventListener("pointercancel", oncancel);
  window.addEventListener("keydown", onkey, true);
  return true;
}

/**
 * A Svelte attachment (`{@attach reorderItem(...)}`) that makes one row of `container` draggable by pointer.
 * `enabled` is read at press time, so a busy list or a single row can switch dragging off.
 */
export function reorderItem(index: number, container: () => HTMLElement | undefined, hooks: ReorderHooks & { enabled?: () => boolean }) {
  return (node: HTMLElement) => {
    const down = (event: PointerEvent) => {
      const list = container();
      if (list && (hooks.enabled?.() ?? true)) startReorder(event, index, list, hooks);
    };
    node.addEventListener("pointerdown", down);
    return () => node.removeEventListener("pointerdown", down);
  };
}
