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
