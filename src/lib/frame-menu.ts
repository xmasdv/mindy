// The native context menu inside the sandboxed message frame. The page-level suppression
// (folder-actions.ts `allowsNativeContextMenu`) does not reach that document, so the frame installs
// its own guard (MessageFrame `installLinkGuards`): the native menu stays only to copy selected text.

/** Inside the message body frame the native menu is kept only to copy selected text. */
export function allowsFrameContextMenu(selectedText: string): boolean {
  return selectedText.trim().length > 0;
}

/**
 * Whether the frame's context menu must be blocked for this event. A link's native menu offers
 * "Open in new window" / "Copy link address", which would bypass the deceptive-link check and the
 * external opener, so links never get it.
 */
export function blocksFrameContextMenu(target: Element | null, selectedText: string): boolean {
  return !!target?.closest?.("a, area") || !allowsFrameContextMenu(selectedText);
}

/**
 * Returns the target `<img>` when a context-menu event landed on a visible, loaded inline image
 * (`src` attribute non-empty, `complete === true`, and `naturalWidth > 0`), including images
 * wrapped inside `<a href="...">`. Uses duck-typing because cross-realm iframe nodes fail
 * `instanceof HTMLImageElement`.
 */
export function inlineImageFromTarget(target: EventTarget | null): HTMLImageElement | null {
  let node = target as (Node & { closest?: (s: string) => Element | null; tagName?: string }) | null;
  if (node && node.nodeType !== 1) node = node.parentNode as typeof node;
  const img = (node?.tagName?.toUpperCase() === "IMG" ? node : node?.closest?.("img")) as HTMLImageElement | null;
  if (!img) return null;
  const rawSrc = img.getAttribute?.("src")?.trim() ?? "";
  if (!rawSrc) return null;
  if (!img.complete || !(img.naturalWidth > 0)) return null;
  return img;
}

/** Translates iframe client coordinates into parent viewport coordinates for anchoring `<Menu>`. */
export function frameClientPoint(
  frameRect: { left: number; top: number },
  event: { clientX: number; clientY: number },
): { x: number; y: number } {
  return {
    x: frameRect.left + event.clientX,
    y: frameRect.top + event.clientY,
  };
}
