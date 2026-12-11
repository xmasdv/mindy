// @vitest-environment happy-dom
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
const install = vi.hoisted(() => vi.fn());
vi.mock("#lib/update-client", () => ({
  updates: { install, check: vi.fn() },
  subscribeUpdates: (listener: (state: unknown) => void) => {
    listener({ status: "available", version: "1.2.3" });
    return () => {};
  },
}));

import UpdateSettings from "./UpdateSettings.svelte";

afterEach(() => vi.unstubAllGlobals());

describe("UpdateSettings install confirmation", () => {
  it("asks in a themed dialog (never window.confirm) and installs only after confirming", async () => {
    const nativeConfirm = vi.fn();
    vi.stubGlobal("confirm", nativeConfirm);
    window.confirm = nativeConfirm;
    const user = userEvent.setup();
    install.mockClear();
    render(UpdateSettings);
    await tick();
    await user.click(screen.getByRole("button", { name: "Install update…" }));
    await tick();
    const dialog = screen.getByRole("alertdialog", { hidden: true });
    expect(dialog.textContent).toContain("Install Mindy 1.2.3?");
    expect(install).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Install", hidden: true }));
    expect(install).toHaveBeenCalledTimes(1);
    expect(nativeConfirm).not.toHaveBeenCalled();
  });

  it("cancelling does not install", async () => {
    const user = userEvent.setup();
    install.mockClear();
    render(UpdateSettings);
    await tick();
    await user.click(screen.getByRole("button", { name: "Install update…" }));
    await tick();
    await user.click(screen.getByRole("button", { name: "Cancel", hidden: true }));
    await tick();
    expect(install).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog", { hidden: true })).toBeNull();
  });
});
