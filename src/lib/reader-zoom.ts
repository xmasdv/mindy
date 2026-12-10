// Zoom for the message body in the reader (CSS zoom on the frame body; never the app UI).
export const ZOOM_MIN = 50;
export const ZOOM_MAX = 300;
export const ZOOM_STEP = 10;
export const ZOOM_DEFAULT = 100;
const KEY = "mindy.readerZoom";

export type ZoomAction = "in" | "out" | "reset";

/** Clamp to 50–300 and snap to the 10% grid; non-finite input gives the default. */
export function clampZoom(value: number): number {
  if (!Number.isFinite(value)) return ZOOM_DEFAULT;
  const snapped = Math.round(value / ZOOM_STEP) * ZOOM_STEP;
  return Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, snapped));
}

export function applyZoomAction(level: number, action: ZoomAction): number {
  if (action === "reset") return ZOOM_DEFAULT;
  return clampZoom(clampZoom(level) + (action === "in" ? ZOOM_STEP : -ZOOM_STEP));
}

interface KeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey?: boolean;
  altKey?: boolean;
}

/** Ctrl +/=/-/0 (also numpad). Returns null for anything else. */
export function zoomKeyAction(e: KeyLike): ZoomAction | null {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return null;
  if (e.key === "+" || e.key === "=") return "in";
  if (e.key === "-" || e.key === "_") return "out";
  if (e.key === "0") return "reset";
  return null;
}

/** Wheel up (negative deltaY) zooms in. Only with Ctrl held. */
export function zoomWheelAction(e: { deltaY: number; ctrlKey: boolean }): ZoomAction | null {
  if (!e.ctrlKey || !e.deltaY) return null;
  return e.deltaY < 0 ? "in" : "out";
}

export function loadZoom(storage: Pick<Storage, "getItem"> | undefined = globalThis.localStorage): number {
  try {
    const raw = storage?.getItem(KEY);
    return raw == null ? ZOOM_DEFAULT : clampZoom(Number(raw));
  } catch {
    return ZOOM_DEFAULT;
  }
}

export function saveZoom(level: number, storage: Pick<Storage, "setItem"> | undefined = globalThis.localStorage): void {
  try {
    storage?.setItem(KEY, String(clampZoom(level)));
  } catch {
    /* ignore */
  }
}
