// @vitest-environment happy-dom
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { buildFolderTree } from "#lib/format";
import type { Folder, FolderRole } from "#lib/types";
import FolderTree from "./FolderTree.svelte";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  currentLocale: () => locale.value,
  tr: (en: string, es: string) => (locale.value === "en" ? en : es),
}));

const folder = (path: string, role: FolderRole | null = null, selectable = true): Folder => ({ path, name: path.split("/").pop()!, role, delimiter: "/", selectable });
const FOLDERS = [folder("INBOX", "inbox"), folder("Sent", "sent"), folder("Projects", null, false), folder("Projects/Alpha"), folder("Projects/Beta"), folder("Zeta")];

function setup(extra: { selectedPath?: string | null } = {}) {
  const onselect = vi.fn();
  const onoptions = vi.fn();
  render(FolderTree, { nodes: buildFolderTree(FOLDERS), accountId: "acc", selectedPath: extra.selectedPath ?? "INBOX", onselect, onoptions });
  return { onselect, onoptions };
}
const items = () => screen.getAllByRole("treeitem");
const names = () => items().map((el) => el.getAttribute("aria-label"));
const focused = () => document.activeElement?.getAttribute("aria-label");

beforeEach(() => {
  locale.value = "en";
});

describe("FolderTree keyboard navigation", () => {
  it("exposes tree/treeitem semantics with levels, selection and expansion", () => {
    setup();
    expect(screen.getByRole("tree", { name: "Folders" })).toBeTruthy();
    expect(names()).toEqual(["Inbox", "Sent", "Projects", "Alpha", "Beta", "Zeta"]);
    const projects = items()[2];
    expect(projects.getAttribute("aria-expanded")).toBe("true");
    expect(projects.getAttribute("aria-level")).toBe("1");
    expect(items()[3].getAttribute("aria-level")).toBe("2");
    expect(items()[0].getAttribute("aria-selected")).toBe("true");
    expect(items()[1].getAttribute("aria-selected")).toBe("false");
  });

  it("has a single tab stop: the selected item", () => {
    setup({ selectedPath: "Sent" });
    expect(items().map((el) => el.getAttribute("tabindex"))).toEqual(["-1", "0", "-1", "-1", "-1", "-1"]);
  });

  it("arrows, Home and End move focus across visible items", async () => {
    const user = userEvent.setup();
    setup();
    items()[0].focus();
    await user.keyboard("{ArrowDown}");
    await tick();
    expect(focused()).toBe("Sent");
    await user.keyboard("{ArrowDown}{ArrowDown}");
    await tick();
    expect(focused()).toBe("Alpha");
    await user.keyboard("{End}");
    await tick();
    expect(focused()).toBe("Zeta");
    await user.keyboard("{Home}");
    await tick();
    expect(focused()).toBe("Inbox");
    await user.keyboard("{ArrowUp}");
    await tick();
    expect(focused()).toBe("Inbox");
    // Roving tabindex follows focus.
    expect(items().filter((el) => el.getAttribute("tabindex") === "0")).toHaveLength(1);
    expect(items()[0].getAttribute("tabindex")).toBe("0");
  });

  it("Left collapses or goes to the parent, Right expands or enters the group", async () => {
    const user = userEvent.setup();
    setup();
    items()[2].focus();
    await user.keyboard("{ArrowLeft}");
    await tick();
    expect(names()).toEqual(["Inbox", "Sent", "Projects", "Zeta"]);
    expect(items()[2].getAttribute("aria-expanded")).toBe("false");
    await user.keyboard("{ArrowRight}");
    await tick();
    expect(names()).toContain("Alpha");
    await user.keyboard("{ArrowRight}");
    await tick();
    expect(focused()).toBe("Alpha");
    await user.keyboard("{ArrowLeft}");
    await tick();
    expect(focused()).toBe("Projects");
  });

  it("Enter selects the focused folder; Enter on a non-selectable group toggles it", async () => {
    const user = userEvent.setup();
    const { onselect } = setup();
    items()[1].focus();
    await user.keyboard("{Enter}");
    expect(onselect).toHaveBeenCalledExactlyOnceWith("Sent");
    items()[2].focus();
    await user.keyboard("{Enter}");
    await tick();
    expect(onselect).toHaveBeenCalledTimes(1);
    expect(items()[2].getAttribute("aria-expanded")).toBe("false");
  });

  it("typeahead jumps to the folder starting with the typed letter", async () => {
    const user = userEvent.setup();
    setup();
    items()[0].focus();
    await user.keyboard("z");
    await tick();
    expect(focused()).toBe("Zeta");
  });

  it("Shift+F10 and the Menu key open the folder menu for the focused folder", async () => {
    const user = userEvent.setup();
    const { onoptions } = setup();
    items()[1].focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(onoptions).toHaveBeenCalledTimes(1);
    expect(onoptions.mock.calls[0][0]).toMatchObject({ path: "Sent" });
    await user.keyboard("{ContextMenu}");
    expect(onoptions).toHaveBeenCalledTimes(2);
  });

  it("mouse selection still works and labels follow the locale", async () => {
    locale.value = "es-419";
    const user = userEvent.setup();
    const { onselect } = setup();
    expect(names()[0]).toBe("Bandeja de entrada");
    expect(screen.getByRole("tree", { name: "Carpetas" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: /^Zeta$/ }));
    expect(onselect).toHaveBeenCalledExactlyOnceWith("Zeta");
  });

  it("marks the folder under a drag only when dragHover names this account and folder", () => {
    const onselect = vi.fn();
    const onoptions = vi.fn();
    const hover = (dragHover: { accountId: string; folder: string } | null) => {
      const view = render(FolderTree, { nodes: buildFolderTree(FOLDERS), accountId: "acc", selectedPath: "INBOX", onselect, onoptions, dragHover });
      const dropHover = (name: string) => screen.getByRole("treeitem", { name }).querySelector(".row")?.classList.contains("drop-hover");
      const result = { zeta: dropHover("Zeta"), inbox: dropHover("Inbox") };
      view.unmount();
      return result;
    };
    expect(hover(null)).toEqual({ zeta: false, inbox: false });
    expect(hover({ accountId: "other", folder: "Zeta" })).toEqual({ zeta: false, inbox: false });
    expect(hover({ accountId: "acc", folder: "Zeta" })).toEqual({ zeta: true, inbox: false });
  });
});

describe("FolderTree unread counts", () => {
  it("shows the number on Inbox and Drafts only, and keeps it in the tooltip of every folder", () => {
    const list = [folder("INBOX", "inbox"), folder("Drafts", "drafts"), folder("Sent", "sent"), folder("Zeta")];
    render(FolderTree, { nodes: buildFolderTree(list), accountId: "acc", selectedPath: "INBOX", onselect: vi.fn(), unseen: () => 7 });
    const seen = items().map((el) => ({
      badge: el.querySelector(".badge")?.textContent ?? null,
      bold: el.querySelector(".name")!.classList.contains("unread"),
      tip: el.querySelector(".label")!.getAttribute("title")!.includes("7"),
    }));
    expect(seen).toEqual([
      { badge: "7", bold: false, tip: true },
      { badge: "7", bold: false, tip: true },
      { badge: null, bold: false, tip: true },
      { badge: null, bold: true, tip: true },
    ]);
  });
});
