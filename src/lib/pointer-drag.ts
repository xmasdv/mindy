// The one pointer-drag primitive. HTML5 drag-and-drop does not reach the Windows webview (the window
// has `dragDropEnabled`), so every drag in the app is built from pointer events: the message list
// (mail/drag.ts) and the reorderable lists of Settings (reorder.ts) share this press/threshold logic.

/** Pixels the pointer must travel from where it went down before a press becomes a drag. */
export const DRAG_THRESHOLD = 12;

/** A pointer that went down and may turn into a drag. */
export interface Press {
  pointerId: number;
  x: number;
  y: number;
  dragging: boolean;
}

export function press(pointerId: number, x: number, y: number): Press {
  return { pointerId, x, y, dragging: false };
}

/**
 * Feeds a pointer position to a press. `ignored`: another pointer; `armed`: not far enough yet;
 * `started`: it crossed the threshold with this move (the caller may still refuse it); `dragging`: already dragging.
 */
export function movePress(p: Press, pointerId: number, x: number, y: number): "ignored" | "armed" | "started" | "dragging" {
  if (p.pointerId !== pointerId) return "ignored";
  if (p.dragging) return "dragging";
  return Math.hypot(x - p.x, y - p.y) >= DRAG_THRESHOLD ? "started" : "armed";
}
