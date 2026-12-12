// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mail } from "#lib/store.svelte";
import { live, resetStore } from "#lib/test-support";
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
});
