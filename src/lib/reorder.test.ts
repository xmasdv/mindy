// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { shiftOf, startReorder, targetIndex, type DragPreview, type ReorderHooks } from "./reorder";
import { DRAG_THRESHOLD, movePress, press } from "./pointer-drag";

describe("the pointer-drag primitive", () => {
  it("is armed until the pointer travels the 12px threshold, ignores other pointers, then keeps dragging", () => {
    expect(DRAG_THRESHOLD).toBe(12);
    const p = press(1, 10, 10);
    expect(movePress(p, 1, 10 + 8, 10)).toBe("armed");
    expect(movePress(p, 1, 10 + DRAG_THRESHOLD - 1, 10)).toBe("armed");
    expect(movePress(p, 2, 100, 100)).toBe("ignored");
    expect(movePress(p, 1, 10 + DRAG_THRESHOLD, 10)).toBe("started");
    p.dragging = true;
    expect(movePress(p, 1, 11, 10)).toBe("dragging");
  });
});

// Three 40px rows: 0-40, 40-80, 80-120.
const ROWS = [{ top: 0, height: 40 }, { top: 40, height: 40 }, { top: 80, height: 40 }];

describe("targetIndex: the dragged row passes a neighbour when its leading edge crosses that neighbour's middle", () => {
  it("stays in place until its edge passes a neighbour's middle", () => {
    expect(targetIndex(0, 19, ROWS)).toBe(0);
    expect(targetIndex(0, 21, ROWS)).toBe(1);
    expect(targetIndex(0, 61, ROWS)).toBe(2);
    expect(targetIndex(2, -19, ROWS)).toBe(2);
    expect(targetIndex(2, -21, ROWS)).toBe(1);
    expect(targetIndex(2, -61, ROWS)).toBe(0);
  });
  it("clamps past either end", () => {
    expect(targetIndex(1, 500, ROWS)).toBe(2);
    expect(targetIndex(1, -500, ROWS)).toBe(0);
  });
});

describe("shiftOf: the rows between the old and the new place make room", () => {
  const down: DragPreview = { from: 0, to: 2, offset: 70, size: 40 };
  const up: DragPreview = { from: 2, to: 0, offset: -70, size: 40 };
  it("the dragged row follows the pointer; the rows it passed move one slot the other way", () => {
    expect([0, 1, 2].map((i) => shiftOf(i, down))).toEqual([70, -40, -40]);
    expect([0, 1, 2].map((i) => shiftOf(i, up))).toEqual([40, 40, -70]);
  });
  it("nothing moves without a drag", () => expect(shiftOf(1, null)).toBe(0));
});

describe("startReorder", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });

  function list() {
    const container = document.createElement("div");
    container.getBoundingClientRect = () => ({ top: 0, bottom: 120, left: 0, right: 100, width: 100, height: 120, x: 0, y: 0, toJSON() {} });
    for (const row of ROWS) {
      const item = document.createElement("div");
      item.setAttribute("data-reorder-item", "");
      item.getBoundingClientRect = () => ({ top: row.top, bottom: row.top + row.height, left: 0, right: 100, width: 100, height: row.height, x: 0, y: row.top, toJSON() {} });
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
    const hooks: ReorderHooks = { onpreview: vi.fn(), onmove: vi.fn() };
    expect(startReorder(down(container.children[from], y, pointerId), from, container, hooks)).toBe(true);
    return hooks;
  };
  const fire = (type: string, y: number, pointerId = 1) => window.dispatchEvent(new PointerEvent(type, { pointerId, clientX: 5, clientY: y }));

  it("previews the row under the pointer and the place it will take, then moves it on release", () => {
    const container = list();
    const hooks = press0(container, 0, 10);
    fire("pointermove", 80);
    expect(hooks.onpreview).toHaveBeenLastCalledWith({ from: 0, to: 2, offset: 70, size: 40 });
    fire("pointerup", 80);
    expect(hooks.onmove).toHaveBeenCalledExactlyOnceWith(0, 2);
    expect(hooks.onpreview).toHaveBeenLastCalledWith(null);
  });

  it("the row never leaves the list: its offset stops at the ends", () => {
    const container = list();
    const hooks = press0(container, 1, 50);
    fire("pointermove", 900);
    expect(hooks.onpreview).toHaveBeenLastCalledWith({ from: 1, to: 2, offset: 40, size: 40 });
    fire("pointermove", -900);
    expect(hooks.onpreview).toHaveBeenLastCalledWith({ from: 1, to: 0, offset: -40, size: 40 });
  });

  it("the new order is asked for before the preview is cleared, in the same call", () => {
    const container = list();
    const calls: string[] = [];
    const hooks: ReorderHooks = { onpreview: (p) => calls.push(p ? "preview" : "clear"), onmove: () => calls.push("move") };
    startReorder(down(container.children[0], 10), 0, container, hooks);
    fire("pointermove", 80);
    fire("pointerup", 80);
    expect(calls.slice(-2)).toEqual(["move", "clear"]);
  });

  it("a click (no travel) moves nothing", () => {
    const container = list();
    const hooks = press0(container, 1, 50);
    fire("pointermove", 52);
    fire("pointerup", 52);
    expect(hooks.onmove).not.toHaveBeenCalled();
  });

  it("Escape and a pointer cancel put the row back without moving anything", () => {
    const container = list();
    const a = press0(container, 0, 10);
    fire("pointermove", 100);
    const escape = new KeyboardEvent("keydown", { key: "Escape", cancelable: true });
    window.dispatchEvent(escape);
    expect(escape.defaultPrevented).toBe(true); // a dialog around the list must not close
    fire("pointerup", 100);
    expect(a.onmove).not.toHaveBeenCalled();
    expect(a.onpreview).toHaveBeenLastCalledWith(null);
    const b = press0(container, 0, 10, 2);
    fire("pointermove", 100, 2);
    fire("pointercancel", 100, 2);
    expect(b.onmove).not.toHaveBeenCalled();
    expect(b.onpreview).toHaveBeenLastCalledWith(null);
  });

  it("ignores a press on a button, another pointer's moves, and a drop back in place", () => {
    const container = list();
    const button = document.createElement("button");
    container.children[0].append(button);
    expect(startReorder(down(button, 10), 0, container, { onpreview: vi.fn(), onmove: vi.fn() })).toBe(false);
    const hooks = press0(container, 0, 10);
    fire("pointermove", 100, 9);
    expect(hooks.onpreview).not.toHaveBeenCalled();
    fire("pointermove", 25);
    fire("pointerup", 25);
    expect(hooks.onmove).not.toHaveBeenCalled();
  });
});
