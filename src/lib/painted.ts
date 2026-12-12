/**
 * Whether an element is actually seen: not removed by `display: none` (its own or an ancestor's),
 * not `visibility: hidden | collapse`, not fully transparent (`opacity: 0` on it or an ancestor),
 * and with a size. The link check counts an image's alt text as link text only when it is seen.
 */
export function isPainted(el: Element): boolean {
  const view = el.ownerDocument.defaultView;
  if (view) {
    const own = view.getComputedStyle(el);
    if (own.visibility === "hidden" || own.visibility === "collapse") return false;
    for (let node: Element | null = el; node; node = node.parentElement) {
      const style = view.getComputedStyle(node);
      if (style.display === "none" || Number.parseFloat(style.opacity) === 0) return false;
    }
  }
  const rect = el.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0;
}
