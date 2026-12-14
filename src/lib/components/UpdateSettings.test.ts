// @vitest-environment happy-dom
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
const install = vi.hoisted(() => vi.fn());
const mockState = vi.hoisted(() => ({
  current: { status: "available", version: "1.2.3" } as Record<string, unknown>,
  listeners: new Set<(state: unknown) => void>(),
}));
vi.mock("#lib/update-client", () => ({
  updates: { install, check: vi.fn() },
  subscribeUpdates: (listener: (state: unknown) => void) => {
    mockState.listeners.add(listener);
    listener(mockState.current);
    return () => { mockState.listeners.delete(listener); };
  },
}));

function emitUpdateState(next: Record<string, unknown>) {
  mockState.current = next;
  for (const listener of mockState.listeners) listener(next);
}

import UpdateSettings from "./UpdateSettings.svelte";

afterEach(() => {
  vi.unstubAllGlobals();
  mockState.current = { status: "available", version: "1.2.3" };
});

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

  it("shows download percentage, byte fallback, and applying stage while installing", async () => {
    render(UpdateSettings);
    await tick();

    emitUpdateState({ status: "installing", progress: { phase: "downloading", downloaded: 2_500_000, total: 5_000_000 } });
    await tick();
    expect(screen.getByText(/Downloading update… 50%/)).toBeTruthy();
    const bar = screen.getByRole("progressbar");
    expect(bar.getAttribute("aria-valuenow")).toBe("50");

    emitUpdateState({ status: "installing", progress: { phase: "downloading", downloaded: 1_572_864, total: null } });
    await tick();
    expect(screen.getByText(/Downloading update… 1\.5 MB/)).toBeTruthy();

    emitUpdateState({ status: "installing", progress: { phase: "applying", downloaded: 5_000_000, total: 5_000_000 } });
    await tick();
    expect(screen.getByText(/Verifying and launching the installer/)).toBeTruthy();
  });
});
