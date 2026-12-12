// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mail } from "#lib/store.svelte";
import { theme } from "#lib/theme.svelte";
import { live, resetStore, select } from "#lib/test-support";
import type { Account } from "#lib/types";
import MessageList from "./MessageList.svelte";
import { domId } from "./MessageRow.svelte";

const locale = vi.hoisted(() => ({ value: "es-419" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string, es: string) => (locale.value === "en" ? en : es), currentLocale: () => locale.value }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;
const COUNT = 500;

/** The rows in the DOM, as their ARIA row indexes. */
const renderedIndexes = (grid: HTMLElement) => within(grid).queryAllByRole("row").map((r) => Number(r.getAttribute("aria-rowindex")));

beforeEach(() => {
  vi.restoreAllMocks();
  resetStore(mail);
  mail.accounts.items = [account];
  mail.list.unified = false;
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.accounts.folders = { a: [{ path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true }] };
  mail.list.messages = Array.from({ length: COUNT }, (_, i) => live("a", "INBOX", i + 1, 1, { subject: `Asunto ${i + 1}` }));
  mail.list.total = COUNT;
});
afterEach(cleanup);

describe("a long message list renders a window of its rows", () => {
  it("keeps the DOM small with 500 messages loaded, and the grid reports every message", () => {
    render(MessageList);
    const grid = screen.getByRole("grid");
    expect(grid.getAttribute("aria-rowcount")).toBe(String(COUNT));
    const indexes = renderedIndexes(grid);
    expect(indexes.length).toBeGreaterThan(0);
    expect(indexes.length).toBeLessThan(60);
    // The window starts at the top and the rows are numbered from their place in the whole list.
    expect(indexes[0]).toBe(1);
    expect(indexes).toEqual(indexes.map((_, i) => i + 1));
  });

  it("renders the date headers of the rows it renders, as rowgroups outside the row count", () => {
    render(MessageList);
    const grid = screen.getByRole("grid");
    const groups = within(grid).getAllByRole("rowgroup");
    expect(groups.length).toBeGreaterThan(0);
    expect(within(groups[0]).getAllByRole("row").length).toBeGreaterThan(0);
  });

  it("moves the rendered window when the list scrolls, and keeps the ARIA indexes of the new rows", async () => {
    render(MessageList);
    const grid = screen.getByRole("grid");
    grid.scrollTop = 20_000;
    grid.dispatchEvent(new Event("scroll"));
    await vi.waitFor(() => expect(renderedIndexes(grid)[0]).toBeGreaterThan(100));
    const indexes = renderedIndexes(grid);
    expect(indexes.length).toBeLessThan(60);
    expect(indexes.at(-1)).toBeLessThanOrEqual(COUNT);
    expect(indexes).toEqual(indexes.map((_, i) => indexes[0] + i));
    // The rows that left the window are gone from the DOM.
    expect(document.getElementById(`msg-${encodeURIComponent(mail.list.messages[0].id)}`)).toBeNull();
  });

  it("brings a keyboard cursor outside the window into the rendered rows", async () => {
    render(MessageList);
    const target = mail.list.messages[400];
    mail.selection.cursorKey = target.id;
    const grid = screen.getByRole("grid");
    await vi.waitFor(() => expect(renderedIndexes(grid)).toContain(401));
    expect(grid.getAttribute("aria-activedescendant")).toBe(`msg-${encodeURIComponent(target.id)}`);
    expect(Number(grid.scrollTop)).toBeGreaterThan(0);
  });

  it("keeps a drag going when its row leaves the rendered window", async () => {
    render(MessageList);
    const grid = screen.getByRole("grid");
    const pressed = mail.list.messages[0];
    await fireEvent.pointerDown(document.getElementById(domId(pressed.id)) as HTMLElement, { button: 0, isPrimary: true, pointerId: 7, clientX: 10, clientY: 10 });
    grid.scrollTop = 20_000;
    await fireEvent.scroll(grid);
    await vi.waitFor(() => expect(document.getElementById(domId(pressed.id))).toBeNull());
    await fireEvent(window, new PointerEvent("pointermove", { pointerId: 7, clientX: 200, clientY: 200 }));
    expect(mail.ui.dragRows).toEqual([pressed.id]);
  });

  it("reports the first row as the active descendant only while it is rendered", async () => {
    render(MessageList);
    const grid = screen.getByRole("grid");
    mail.selection.cursorKey = mail.list.messages[0].id;
    await vi.waitFor(() => expect(grid.getAttribute("aria-activedescendant")).toBe(`msg-${encodeURIComponent(mail.list.messages[0].id)}`));
  });

  it("reports no active descendant once the cursor row has scrolled out of the rendered rows", async () => {
    render(MessageList);
    const grid = screen.getByRole("grid");
    mail.selection.cursorKey = mail.list.messages[0].id;
    await vi.waitFor(() => expect(grid.getAttribute("aria-activedescendant")).toBe(`msg-${encodeURIComponent(mail.list.messages[0].id)}`));
    grid.scrollTop = 20_000;
    grid.dispatchEvent(new Event("scroll"));
    await vi.waitFor(() => expect(renderedIndexes(grid)[0]).toBeGreaterThan(100));
    expect(grid.getAttribute("aria-activedescendant")).toBeNull();
  });
});

// ---- Layout and anchoring. The rendered rects are mocked: the list sits at (300, 100) and every row or header has its mocked height. ----

const LIST = { left: 300, top: 100, width: 600, height: 400 };
const HEAD_PX = 28;
/** The rendered height of every message row; a test changes it to simulate a new theme or width. */
const rowPx = { value: 50 };

function fakeRect(x: number, y: number, width: number, height: number): DOMRect {
  return { x, y, left: x, top: y, width, height, right: x + width, bottom: y + height, toJSON() { return this; } } as DOMRect;
}

function mockLayoutRects() {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.getAttribute("role") === "grid") return fakeRect(LIST.left, LIST.top, LIST.width, LIST.height);
    if (this.getAttribute("role") === "row") return fakeRect(0, 0, LIST.width, rowPx.value);
    if (this.classList.contains("group-head")) return fakeRect(0, 0, LIST.width, HEAD_PX);
    return fakeRect(0, 0, 0, 0);
  });
}

/** The laid-out height of the list: its spacers plus the rendered rows and headers. */
function layoutHeight(grid: HTMLElement): number {
  const spacers = [...grid.querySelectorAll<HTMLElement>(".spacer")].reduce((sum, el) => sum + Number.parseFloat(el.style.height), 0);
  return spacers + grid.querySelectorAll('[role="row"]').length * rowPx.value + grid.querySelectorAll(".group-head").length * HEAD_PX;
}

describe("the virtual layout follows the rows as they render", () => {
  beforeEach(() => {
    rowPx.value = 50;
    theme.set("light");
    mockLayoutRects();
  });
  afterEach(() => {
    theme.set("light");
    vi.unstubAllGlobals();
  });

  it("measures every row again after a theme change, so the off-screen rows take the new height", async () => {
    render(MessageList);
    const grid = screen.getByRole("grid");
    grid.scrollTop = 20_000;
    grid.dispatchEvent(new Event("scroll"));
    await vi.waitFor(() => expect(renderedIndexes(grid)[0]).toBeGreaterThan(100));
    const before = layoutHeight(grid);
    rowPx.value = 70;
    theme.set("aire");
    await vi.waitFor(() => expect(layoutHeight(grid)).toBe(before + COUNT * 20));
  });

  it("measures every row again after a width change, dropping the heights measured at the old width", async () => {
    const width = { value: 600 };
    const resizeCallbacks: Array<() => void> = [];
    vi.stubGlobal("ResizeObserver", class {
      constructor(callback: () => void) { resizeCallbacks.push(callback); }
      observe() {}
      unobserve() {}
      disconnect() {}
    });
    const descriptor = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => width.value });
    try {
      render(MessageList);
      const grid = screen.getByRole("grid");
      grid.scrollTop = 20_000;
      grid.dispatchEvent(new Event("scroll"));
      await vi.waitFor(() => expect(renderedIndexes(grid)[0]).toBeGreaterThan(100));
      const before = layoutHeight(grid);
      width.value = 900;
      rowPx.value = 70;
      resizeCallbacks.forEach((callback) => callback());
      await vi.waitFor(() => expect(layoutHeight(grid)).toBe(before + COUNT * 20));
    } finally {
      Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
      if (descriptor) Object.defineProperty(HTMLElement.prototype, "clientWidth", descriptor);
    }
  });
});

describe("menus opened without a pointer anchor to their row, mounted or not", () => {
  beforeEach(() => {
    rowPx.value = 50;
    theme.set("light");
    mockLayoutRects();
  });
  afterEach(() => {
    theme.set("light");
  });

  it("the global Move to menu of a row that is not rendered sits inside the list", async () => {
    render(MessageList);
    const grid = screen.getByRole("grid");
    mail.selection.cursorKey = mail.list.messages[400].id;
    await vi.waitFor(() => expect(renderedIndexes(grid)).toContain(401));
    grid.scrollTop = 0;
    grid.dispatchEvent(new Event("scroll"));
    await vi.waitFor(() => expect(renderedIndexes(grid)).not.toContain(401));
    mail.requestMoveMenu();
    const menu = await screen.findByRole("menu");
    await vi.waitFor(() => expect(menu.style.left).toBe(`${LIST.left + 24}px`));
    const top = Number.parseFloat(menu.style.top);
    expect(top).toBeGreaterThanOrEqual(LIST.top);
    expect(top).toBeLessThanOrEqual(LIST.top + LIST.height);
  });

  it("a multi-selection's keyboard menu anchors on the cursor row when the first selected row is not rendered", async () => {
    render(MessageList);
    const grid = screen.getByRole("grid");
    mail.selection.cursorKey = mail.list.messages[400].id;
    await vi.waitFor(() => expect(renderedIndexes(grid)).toContain(401));
    select(mail, [mail.list.messages[0].id, mail.list.messages[400].id]);
    await fireEvent.keyDown(grid, { key: "ContextMenu" });
    const menu = await screen.findByRole("menu");
    await vi.waitFor(() => expect(menu.style.left).toBe(`${LIST.left + 24}px`));
    // The cursor row is near the bottom of the list; the first selected row (above the window) would clamp to its top.
    expect(Number.parseFloat(menu.style.top)).toBeGreaterThan(LIST.top + 88);
  });

  it("a menu whose rows are not rendered anchors by the virtual layout, not at the fallback place", async () => {
    render(MessageList);
    const grid = screen.getByRole("grid");
    mail.selection.cursorKey = mail.list.messages[400].id;
    await vi.waitFor(() => expect(renderedIndexes(grid)).toContain(401));
    mail.ui.menu = { at: null, rows: [mail.list.messages[200].id, mail.list.messages[201].id] };
    const menu = await screen.findByRole("menu");
    await vi.waitFor(() => expect(menu.style.left).toBe(`${LIST.left + 24}px`));
    const top = Number.parseFloat(menu.style.top);
    expect(top).toBeGreaterThan(LIST.top);
    expect(top).toBeLessThanOrEqual(LIST.top + LIST.height);
  });
});

describe("a drag holds its pointer capture on the list", () => {
  it("captures the pointer on the list grid once the drag starts, not on the pressed row", async () => {
    const captures: Array<{ el: Element; pointerId: number }> = [];
    const descriptor = Object.getOwnPropertyDescriptor(Element.prototype, "setPointerCapture");
    Object.defineProperty(Element.prototype, "setPointerCapture", {
      configurable: true,
      value(this: Element, pointerId: number) { captures.push({ el: this, pointerId }); },
    });
    try {
      render(MessageList);
      const grid = screen.getByRole("grid");
      const pressed = mail.list.messages[0];
      await fireEvent.pointerDown(document.getElementById(domId(pressed.id)) as HTMLElement, { button: 0, isPrimary: true, pointerId: 7, clientX: 10, clientY: 10 });
      await fireEvent(window, new PointerEvent("pointermove", { pointerId: 7, clientX: 200, clientY: 200 }));
      expect(mail.ui.dragRows).toEqual([pressed.id]);
      expect(captures.map((c) => c.pointerId)).toEqual([7]);
      expect(captures[0].el).toBe(grid);
    } finally {
      Reflect.deleteProperty(Element.prototype, "setPointerCapture");
      if (descriptor) Object.defineProperty(Element.prototype, "setPointerCapture", descriptor);
    }
  });
});
