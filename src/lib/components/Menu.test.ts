// @vitest-environment happy-dom
import { render, screen, fireEvent } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { describe, expect, it, vi } from "vitest";
import Menu, { type MenuItem } from "./Menu.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

function setup(items: MenuItem[], onclose = vi.fn()) {
  const opener = document.createElement("button");
  opener.textContent = "opener";
  document.body.append(opener);
  opener.focus();
  const view = render(Menu, { x: 10, y: 10, items, label: "Actions", onclose });
  return { opener, onclose, ...view };
}
const run = vi.fn();
const base = (): MenuItem[] => [
  { label: "Reply", run: () => run("reply") },
  { label: "Archive", run: () => run("archive") },
  { label: "Broken", disabled: true, run },
  { label: "Delete", danger: true, run: () => run("delete") },
];
const focusedLabel = () => document.activeElement?.textContent?.trim();

describe("Menu (the one menu primitive)", () => {
  it("is a labelled menu whose first enabled item takes focus", async () => {
    setup(base());
    await tick();
    expect(screen.getByRole("menu", { name: "Actions" })).toBeTruthy();
    expect(screen.getAllByRole("menuitem")).toHaveLength(4);
    expect(focusedLabel()).toBe("Reply");
  });

  it("arrows wrap and skip disabled items; Home/End jump", async () => {
    const user = userEvent.setup();
    setup(base());
    await tick();
    await user.keyboard("{ArrowDown}");
    expect(focusedLabel()).toBe("Archive");
    await user.keyboard("{ArrowDown}");
    expect(focusedLabel()).toBe("Delete");
    await user.keyboard("{ArrowDown}");
    expect(focusedLabel()).toBe("Reply");
    await user.keyboard("{ArrowUp}");
    expect(focusedLabel()).toBe("Delete");
    await user.keyboard("{Home}");
    expect(focusedLabel()).toBe("Reply");
    await user.keyboard("{End}");
    expect(focusedLabel()).toBe("Delete");
  });

  it("typeahead focuses the next item starting with the typed text", async () => {
    const user = userEvent.setup();
    setup(base());
    await tick();
    await user.keyboard("d");
    expect(focusedLabel()).toBe("Delete");
    await user.keyboard("a");
    // "da" matches nothing: focus stays.
    expect(focusedLabel()).toBe("Delete");
  });

  it("Enter closes then runs the focused item; a disabled item never runs", async () => {
    run.mockClear();
    const user = userEvent.setup();
    const { onclose } = setup(base());
    await tick();
    await user.keyboard("{ArrowDown}{Enter}");
    expect(onclose).toHaveBeenCalledTimes(1);
    expect(run).toHaveBeenCalledExactlyOnceWith("archive");
    await fireEvent.click(screen.getByRole("menuitem", { name: "Broken" }));
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("Escape closes and focus returns to the opener", async () => {
    const user = userEvent.setup();
    const { onclose, opener, unmount } = setup(base());
    await tick();
    await user.keyboard("{Escape}");
    expect(onclose).toHaveBeenCalledTimes(1);
    unmount();
    expect(document.activeElement).toBe(opener);
  });

  it("closes on a pointer press outside, not inside", async () => {
    const { onclose } = setup(base());
    await tick();
    await fireEvent.pointerDown(screen.getByRole("menu"));
    expect(onclose).not.toHaveBeenCalled();
    await fireEvent.pointerDown(document.body);
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it("shows the empty label the caller passes when a submenu has no entries", async () => {
    const user = userEvent.setup();
    render(Menu, { x: 10, y: 10, items: [{ label: "Move to…", submenu: [] }], label: "Actions", emptyLabel: "No accounts yet", onclose: vi.fn() });
    await tick();
    await user.click(screen.getByRole("menuitem", { name: "Move to…" }));
    expect(screen.getByText("No accounts yet")).toBeTruthy();
  });

  it("renders no empty row for an empty submenu when the caller gives no empty label", async () => {
    const user = userEvent.setup();
    const { container } = render(Menu, { x: 10, y: 10, items: [{ label: "Move to…", submenu: [] }], label: "Actions", onclose: vi.fn() });
    await tick();
    await user.click(screen.getByRole("menuitem", { name: "Move to…" }));
    expect(screen.getByRole("menu", { name: "Move to…" })).toBeTruthy();
    expect(container.querySelector(".empty")).toBeNull();
  });

  it("opens submenus with ArrowRight and leaves them with ArrowLeft; headings and separators are not items", async () => {
    const user = userEvent.setup();
    const choose = vi.fn();
    setup([
      { label: "Open", run },
      { label: "Move to…", separator: true, submenu: [{ label: "Account", heading: true }, { label: "Inbox", run: choose }, { label: "Spam", run }] },
    ]);
    await tick();
    expect(screen.getAllByRole("separator")).toHaveLength(1);
    await user.keyboard("{ArrowDown}");
    expect(focusedLabel()).toBe("Move to…");
    expect(screen.getByRole("menuitem", { name: "Move to…" }).getAttribute("aria-expanded")).toBe("false");
    await user.keyboard("{ArrowRight}");
    await tick();
    expect(focusedLabel()).toBe("Inbox");
    expect(screen.queryByRole("menuitem", { name: "Account" })).toBeNull();
    await user.keyboard("{ArrowLeft}");
    expect(focusedLabel()).toBe("Move to…");
    await user.keyboard("{ArrowRight}{Enter}");
    await tick();
    expect(choose).toHaveBeenCalledTimes(1);
  });
});

describe("Menu registers itself as open state", () => {
  it("modals.menuOpen is true while a menu is mounted and false after it closes (the page stands its shortcuts aside by state, not by DOM)", async () => {
    const { modals } = await import("#lib/modal-state.svelte");
    expect(modals.menuOpen).toBe(false);
    const view = setup(base());
    await tick();
    expect(modals.menuOpen).toBe(true);
    view.unmount();
    await tick();
    expect(modals.menuOpen).toBe(false);
  });
});
