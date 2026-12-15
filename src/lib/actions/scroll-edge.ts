import type { Action } from "svelte/action";

const EDGE_EPSILON = 2;

export function hasOverflowEnd(
  node: Pick<HTMLElement, "scrollTop" | "clientHeight" | "scrollHeight">,
  afterHeight = 0,
): boolean {
  const contentHeight = node.scrollHeight - afterHeight;
  const canScroll = contentHeight - node.clientHeight > EDGE_EPSILON;
  if (!canScroll) return false;
  return node.scrollTop + node.clientHeight < node.scrollHeight - EDGE_EPSILON;
}

function afterBoxHeight(node: HTMLElement): number {
  if (node.getAttribute("data-can-scroll") !== "true") return 0;
  if (typeof getComputedStyle !== "function") return 0;
  const h = parseFloat(getComputedStyle(node, "::after").height);
  return Number.isFinite(h) ? h : 0;
}

/**
 * Tracks whether a scrollable container overflows (`data-can-scroll="true"`) and has more
 * content below the fold (`data-overflow-end="true"`), enabling the shared bottom-edge fade
 * overlay and breathing-room treatment in `app.css`.
 */
export const scrollEdge: Action<HTMLElement> = (node) => {
  node.setAttribute("data-scroll-edge", "");

  let raf = 0;
  const update = () => {
    const afterH = afterBoxHeight(node);
    const canScroll = node.scrollHeight - afterH - node.clientHeight > EDGE_EPSILON;
    node.setAttribute("data-can-scroll", canScroll ? "true" : "false");
    node.setAttribute("data-overflow-end", canScroll && hasOverflowEnd(node, afterH) ? "true" : "false");
  };
  const schedule = () => {
    if (raf) return;
    if (typeof requestAnimationFrame === "function") {
      raf = requestAnimationFrame(() => {
        raf = 0;
        update();
      });
    } else {
      update();
    }
  };

  update();
  node.addEventListener("scroll", update, { passive: true });

  const ro = typeof ResizeObserver !== "undefined" ? new ResizeObserver(schedule) : null;
  ro?.observe(node);
  if (node.firstElementChild) ro?.observe(node.firstElementChild);

  const mo = typeof MutationObserver !== "undefined" ? new MutationObserver(schedule) : null;
  mo?.observe(node, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ["style", "open", "hidden"],
  });

  return {
    destroy() {
      if (raf && typeof cancelAnimationFrame === "function") cancelAnimationFrame(raf);
      node.removeEventListener("scroll", update);
      ro?.disconnect();
      mo?.disconnect();
      node.removeAttribute("data-scroll-edge");
      node.removeAttribute("data-can-scroll");
      node.removeAttribute("data-overflow-end");
    },
  };
};
