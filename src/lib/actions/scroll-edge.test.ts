// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { hasOverflowEnd, scrollEdge } from "./scroll-edge";

function makeScroller(props: { scrollHeight: number; clientHeight: number; scrollTop: number }) {
  const el = document.createElement("div");
  let top = props.scrollTop;
  Object.defineProperty(el, "scrollHeight", { configurable: true, get: () => props.scrollHeight });
  Object.defineProperty(el, "clientHeight", { configurable: true, get: () => props.clientHeight });
  Object.defineProperty(el, "scrollTop", {
    configurable: true,
    get: () => top,
    set: (v: number) => {
      top = v;
    },
  });
  document.body.appendChild(el);
  return { el, setScrollTop: (v: number) => { top = v; } };
}

describe("scrollEdge", () => {
  it("reports no overflow when content fits", () => {
    expect(hasOverflowEnd({ scrollHeight: 300, clientHeight: 300, scrollTop: 0 })).toBe(false);
    const { el } = makeScroller({ scrollHeight: 300, clientHeight: 300, scrollTop: 0 });
    const handle = scrollEdge(el);
    expect(el.hasAttribute("data-scroll-edge")).toBe(true);
    expect(el.getAttribute("data-can-scroll")).toBe("false");
    expect(el.getAttribute("data-overflow-end")).toBe("false");
    handle?.destroy?.();
    el.remove();
  });

  it("reports overflow in the middle and clears when scrolled to the end", () => {
    const { el, setScrollTop } = makeScroller({ scrollHeight: 600, clientHeight: 200, scrollTop: 0 });
    const handle = scrollEdge(el);
    expect(el.getAttribute("data-can-scroll")).toBe("true");
    expect(el.getAttribute("data-overflow-end")).toBe("true");

    setScrollTop(150);
    el.dispatchEvent(new Event("scroll"));
    expect(el.getAttribute("data-overflow-end")).toBe("true");

    // Within 2px epsilon of the end counts as at the end.
    setScrollTop(399);
    el.dispatchEvent(new Event("scroll"));
    expect(el.getAttribute("data-overflow-end")).toBe("false");

    // Scrolling back up restores the fade.
    setScrollTop(200);
    el.dispatchEvent(new Event("scroll"));
    expect(el.getAttribute("data-overflow-end")).toBe("true");

    handle?.destroy?.();
    expect(el.hasAttribute("data-scroll-edge")).toBe(false);
    expect(el.hasAttribute("data-can-scroll")).toBe(false);
    expect(el.hasAttribute("data-overflow-end")).toBe(false);
    el.remove();
  });
});
