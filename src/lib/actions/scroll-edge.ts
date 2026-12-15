import type { Action } from "svelte/action";

const EDGE_EPSILON = 2;

export function hasOverflowEnd(node: Pick<HTMLElement, "scrollTop" | "clientHeight" | "scrollHeight">): boolean {
  const canScroll = node.scrollHeight - node.clientHeight > EDGE_EPSILON;
  if (!canScroll) return false;
  return node.scrollTop + node.clientHeight < node.scrollHeight - EDGE_EPSILON;
}

/**
 * Tracks whether a scrollable container has more content below the fold (`data-overflow-end="true"`),
 * enabling the shared bottom-edge fade overlay and breathing-room treatment in `app.css`.
 */
export const scrollEdge: Action<HTMLElement> = (node) => {
  node.setAttribute("data-scroll-edge", "");

  let raf = 0;
  const update = () => {
    node.setAttribute("data-overflow-end", hasOverflowEnd(node) ? "true" : "false");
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
      node.removeAttribute("data-overflow-end");
    },
  };
};
