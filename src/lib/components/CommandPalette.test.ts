// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import CommandPalette from "./CommandPalette.svelte";
import type { PaletteCommand } from "#lib/command-palette";
import { mail } from "#lib/store.svelte";
import { theme } from "#lib/theme.svelte";
import { ui } from "#lib/ui.svelte";
import { live, resetStore, rowKey } from "#lib/test-support";
import type { Account, Folder } from "#lib/types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const workAccount = { id: "acc-1", email: "ada@work.example", displayName: "Work" } as Account;
const folders: Folder[] = [
  { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
  { path: "Archive", name: "Archive", delimiter: "/", role: "archive", selectable: true },
  { path: "Projects", name: "Projects", delimiter: "/", role: null, selectable: true },
];

beforeEach(() => {
  vi.restoreAllMocks();
  resetStore(mail);
  ui.settingsOpen = false;
  ui.shortcutsOpen = false;
  ui.paletteOpen = false;
  mail.accounts.items = [workAccount];
  mail.accounts.folders = { "acc-1": folders };
  mail.list.current = { accountId: "acc-1", folder: "INBOX" };
});

afterEach(cleanup);

describe("CommandPalette component", () => {
  it("renders accessible dialog, combobox, listbox, and updates aria-activedescendant on ArrowDown/ArrowUp", async () => {
    const user = userEvent.setup();
    const runFirst = vi.fn();
    const runSecond = vi.fn();
    const onclose = vi.fn();
    const commands: PaletteCommand[] = [
      { id: "one", title: "New message", category: "actions", run: runFirst },
      { id: "two", title: "Open settings", category: "actions", run: runSecond },
    ];

    render(CommandPalette, { onclose, commands });
    await tick();

    const dialog = screen.getByRole("dialog", { name: "Command palette", hidden: true });
    expect(dialog.getAttribute("aria-modal")).toBe("true");

    const input = screen.getByRole("combobox", { name: "Filter commands", hidden: true });
    const listbox = screen.getByRole("listbox", { name: "Matching commands", hidden: true });
    expect(input.getAttribute("aria-controls")).toBe(listbox.id);

    const options = screen.getAllByRole("option", { hidden: true });
    expect(options).toHaveLength(2);
    expect(input.getAttribute("aria-activedescendant")).toBe(options[0].id);
    expect(options[0].getAttribute("aria-selected")).toBe("true");

    await user.keyboard("{ArrowDown}");
    expect(input.getAttribute("aria-activedescendant")).toBe(options[1].id);
    expect(options[1].getAttribute("aria-selected")).toBe("true");

    await user.keyboard("{Enter}");
    expect(onclose).toHaveBeenCalledTimes(1);
    expect(runSecond).toHaveBeenCalledTimes(1);
    expect(runFirst).not.toHaveBeenCalled();
  });

  it("dismisses on Escape and backdrop click", async () => {
    const user = userEvent.setup();
    const onclose = vi.fn();
    render(CommandPalette, { onclose, commands: [{ id: "a", title: "Sync", category: "actions", run: vi.fn() }] });
    await tick();

    await user.keyboard("{Escape}");
    expect(onclose).toHaveBeenCalledTimes(1);

    const dialog = screen.getByRole("dialog", { name: "Command palette", hidden: true });
    await fireEvent.click(dialog);
    expect(onclose).toHaveBeenCalledTimes(2);
  });

  it("filters commands live and shows empty state when nothing matches", async () => {
    const user = userEvent.setup();
    const runSettings = vi.fn();
    const commands: PaletteCommand[] = [
      { id: "compose", title: "New message", category: "actions", run: vi.fn() },
      { id: "settings", title: "Open settings", category: "actions", run: runSettings },
    ];

    render(CommandPalette, { onclose: vi.fn(), commands });
    await tick();

    const input = screen.getByRole("combobox", { name: "Filter commands", hidden: true });
    await user.type(input, "sett");
    const options = screen.getAllByRole("option", { hidden: true });
    expect(options).toHaveLength(1);
    expect(options[0].textContent).toContain("Open settings");

    await user.clear(input);
    await user.type(input, "zzzzzz");
    expect(screen.queryAllByRole("option", { hidden: true })).toHaveLength(0);
    expect(screen.getByText("No matching commands.")).toBeTruthy();
  });

  it("builds live commands for folder navigation, moving selected messages, and toggling theme", async () => {
    const user = userEvent.setup();
    const selectFolder = vi.spyOn(mail, "selectFolder").mockResolvedValue(undefined as never);
    const moveSelected = vi.spyOn(mail, "moveSelected").mockResolvedValue(undefined as never);
    const setTheme = vi.spyOn(theme, "set").mockImplementation(() => {});

    const msg1 = live("acc-1", "INBOX", 10, 1, { subject: "One" });
    const msg2 = live("acc-1", "INBOX", 11, 1, { subject: "Two" });
    mail.list.messages = [msg1, msg2];
    const k1 = rowKey(msg1);
    const k2 = rowKey(msg2);
    mail.selectRow(k1, true, false);
    mail.selectRow(k2, true, false);

    const onclose = vi.fn();
    const view = render(CommandPalette, { onclose });
    await tick();

    const input = screen.getByRole("combobox", { name: "Filter commands", hidden: true });

    // Move selected messages to Projects
    await user.type(input, "move projects");
    const moveOpt = screen.getAllByRole("option", { hidden: true })[0];
    expect(moveOpt.textContent).toContain("Move 2 messages to Projects");
    await user.keyboard("{Enter}");
    expect(moveSelected).toHaveBeenCalledWith("acc-1", "Projects", [k1, k2]);
    expect(onclose).toHaveBeenCalledTimes(1);

    // Jump to folder
    view.unmount();
    const view2 = render(CommandPalette, { onclose });
    await tick();
    const input2 = screen.getByRole("combobox", { name: "Filter commands", hidden: true });
    await user.type(input2, "go to archive");
    await user.keyboard("{Enter}");
    expect(selectFolder).toHaveBeenCalledWith("acc-1", "Archive");

    // Toggle theme
    view2.unmount();
    render(CommandPalette, { onclose });
    await tick();
    const input3 = screen.getByRole("combobox", { name: "Filter commands", hidden: true });
    await user.type(input3, "theme");
    await user.keyboard("{Enter}");
    expect(setTheme).toHaveBeenCalledTimes(1);
  });
});
