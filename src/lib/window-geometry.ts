export interface WindowGeometryInput {
  innerPosition: { x: number; y: number };
  innerSize: { width: number; height: number };
  scaleFactor: number;
  workArea: {
    position: { x: number; y: number };
    size: { width: number; height: number };
  };
  innerHeightCss: number;
  devicePixelRatio: number;
  maximized: boolean;
}

/**
 * Computes how many CSS pixels at the bottom of a maximized window overflow
 * either the monitor's work area or the native client area (when the webview
 * is taller than the client HWND). Returns 0 when not maximized.
 */
export function bottomClip(input: WindowGeometryInput): number {
  if (!input.maximized || input.scaleFactor <= 0) return 0;
  const dpr = input.devicePixelRatio > 0 ? input.devicePixelRatio : input.scaleFactor;

  const clientBottom = input.innerPosition.y + input.innerSize.height;
  const workBottom = input.workArea.position.y + input.workArea.size.height;
  const clientOverhangCss = Math.max(0, clientBottom - workBottom) / input.scaleFactor;

  const webviewHeightPx = input.innerHeightCss * dpr;
  const webviewOverhangCss = Math.max(0, webviewHeightPx - input.innerSize.height) / dpr;

  const total = clientOverhangCss + webviewOverhangCss;
  return total > 0 ? Math.ceil(total) : 0;
}
