// @vitest-environment happy-dom
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { describe, expect, it, vi } from "vitest";
import ConfirmDialog from "./ConfirmDialog.svelte";
import LinkWarningDialog from "./LinkWarningDialog.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

function confirm(props: Partial<{ danger: boolean }> = {}) {
  const opener = document.createElement("button");
  opener.textContent = "open";
  document.body.append(opener);
  opener.focus();
  const onconfirm = vi.fn();
  const oncancel = vi.fn();
  const view = render(ConfirmDialog, { title: "Delete it?", message: "This cannot be undone.", confirmLabel: "Delete", onconfirm, oncancel, ...props });
  return { opener, onconfirm, oncancel, ...view };
}

describe("dialogs (Modal primitive)", () => {
  it("is one modal alertdialog named by its visible title and described by its message", async () => {
    confirm();
    await tick();
    const dialog = screen.getByRole("alertdialog", { name: "Delete it?", hidden: true });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    expect(dialog.getAttribute("aria-describedby")).toBeTruthy();
    expect(document.getElementById(dialog.getAttribute("aria-describedby")!)?.textContent).toBe("This cannot be undone.");
    // No nested second dialog naming the same thing.
    expect(document.querySelectorAll("[role=alertdialog], [role=dialog], dialog")).toHaveLength(1);
  });

  it("Escape asks to close; confirm and cancel buttons call their handlers", async () => {
    const user = userEvent.setup();
    const { onconfirm, oncancel } = confirm();
    await tick();
    await user.keyboard("{Escape}");
    expect(oncancel).toHaveBeenCalledTimes(1);
    await user.click(screen.getByRole("button", { name: "Delete", hidden: true }));
    expect(onconfirm).toHaveBeenCalledTimes(1);
  });

  it("traps Tab inside the dialog in both directions", async () => {
    const user = userEvent.setup();
    confirm();
    await tick();
    const cancel = screen.getByRole("button", { name: "Cancel", hidden: true });
    const ok = screen.getByRole("button", { name: "Delete", hidden: true });
    ok.focus();
    await user.tab();
    expect(document.activeElement).toBe(cancel);
    await user.tab({ shift: true });
    expect(document.activeElement).toBe(ok);
  });

  it("returns focus to the opener when it closes", async () => {
    const { opener, unmount } = confirm();
    await tick();
    unmount();
    expect(document.activeElement).toBe(opener);
  });

  it("the link warning is the same primitive and shows both hosts", async () => {
    render(LinkWarningDialog, { shownHost: "bank.example", realHost: "evil.test", onconfirm: vi.fn(), oncancel: vi.fn() });
    await tick();
    const dialog = screen.getByRole("alertdialog", { name: "This link doesn’t go where it says", hidden: true });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    expect(dialog.textContent).toContain("bank.example");
    expect(dialog.textContent).toContain("evil.test");
  });
});
