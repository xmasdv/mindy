// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { indexAtY, startReorder } from "./reorder";
import { DRAG_THRESHOLD, movePress, press } from "./pointer-drag";

describe("the pointer-drag primitive", () => {
  it("is armed until the pointer travels the threshold, ignores other pointers, then keeps dragging", () => {
    const p = press(1, 10, 10);
    expect(movePress(p, 1, 10 + DRAG_THRESHOLD - 1, 10)).toBe("armed");
    expect(movePress(p, 2, 100, 100)).toBe("ignored");
    expect(movePress(p, 1, 10 + DRAG_THRESHOLD, 10)).toBe("started");
    p.dragging = true;
    expect(movePress(p, 1, 11, 10)).toBe("dragging");
  });
});

describe("indexAtY", () => {
  const spans = [{ top: 0, bottom: 40 }, { top: 40, bottom: 80 }, { top: 80, bottom: 120 }];
  it("finds the item under the pointer and clamps outside the list", () => {
    expect(indexAtY(10, spans)).toBe(0);
    expect(indexAtY(60, spans)).toBe(1);
    expect(indexAtY(500, spans)).toBe(2);
    expect(indexAtY(-5, spans)).toBe(0);
    expect(indexAtY(10, [])).toBe(-1);
  });
});

describe("startReorder", () => {
  afterEach(() => { document.body.innerHTML = ""; });

  function list() {
    const container = document.createElement("div");
    for (let i = 0; i < 3; i++) {
      const item = document.createElement("div");
      item.setAttribute("data-reorder-item", "");
      item.getBoundingClientRect = () => ({ top: i * 40, bottom: i * 40 + 40, left: 0, right: 100, width: 100, height: 40, x: 0, y: i * 40, toJSON() {} });
      container.append(item);
    }
    document.body.append(container);
    return container;
  }
  /** A primary-button pointerdown whose target is `target` (the listener reads `event.target`). */
  const down = (target: Element, y: number, pointerId = 1) => {
    const event = new PointerEvent("pointerdown", { button: 0, isPrimary: true, pointerId, clientX: 5, clientY: y, bubbles: true });
    Object.defineProperty(event, "target", { value: target });
    return event;
  };
  const press0 = (container: HTMLElement, from: number, y: number, pointerId = 1) => {
    const hooks = { onover: vi.fn(), onmove: vi.fn() };
    const event = down(container.children[from], y, pointerId);
    expect(startReorder(event, from, container, hooks)).toBe(true);
    return hooks;
  };
  const fire = (type: string, y: number, pointerId = 1) => window.dispatchEvent(new PointerEvent(type, { pointerId, clientX: 5, clientY: y }));

  it("moves the row dropped over another row", () => {
    const container = list();
    const hooks = press0(container, 0, 10);
    fire("pointermove", 100);
    expect(hooks.onover).toHaveBeenLastCalledWith(2);
    fire("pointerup", 100);
    expect(hooks.onmove).toHaveBeenCalledExactlyOnceWith(0, 2);
    expect(hooks.onover).toHaveBeenLastCalledWith(null);
  });

  it("a click (no travel) moves nothing", () => {
    const container = list();
    const hooks = press0(container, 1, 50);
    fire("pointermove", 52);
    fire("pointerup", 52);
    expect(hooks.onmove).not.toHaveBeenCalled();
  });

  it("Escape and a pointer cancel end the gesture without moving anything", () => {
    const container = list();
    const a = press0(container, 0, 10);
    fire("pointermove", 100);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    fire("pointerup", 100);
    expect(a.onmove).not.toHaveBeenCalled();
    const b = press0(container, 0, 10, 2);
    fire("pointermove", 100, 2);
    fire("pointercancel", 100, 2);
    expect(b.onmove).not.toHaveBeenCalled();
  });

  it("ignores a press on a button, another pointer's moves, and a drop on the same row", () => {
    const container = list();
    const button = document.createElement("button");
    container.children[0].append(button);
    const hooks = { onover: vi.fn(), onmove: vi.fn() };
    expect(startReorder(down(button, 10), 0, container, hooks)).toBe(false);
    const h2 = press0(container, 0, 10);
    fire("pointermove", 100, 9);
    expect(h2.onover).not.toHaveBeenCalled();
    fire("pointermove", 20);
    fire("pointerup", 20);
    expect(h2.onmove).not.toHaveBeenCalled();
  });
});
