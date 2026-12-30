// @vitest-environment happy-dom
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { getLastCategory, setLastCategory } from "#lib/settings-nav";
import { ui } from "#lib/ui.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const mockState = vi.hoisted(() => ({
  current: { status: "unconfigured" } as Record<string, unknown>,
  listeners: new Set<(state: unknown) => void>(),
}));

vi.mock("#lib/update-client", () => ({
  updates: { start: vi.fn(), check: vi.fn(), install: vi.fn() },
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

import UpdateNotice from "./UpdateNotice.svelte";

afterEach(() => {
  mockState.current = { status: "unconfigured" };
  ui.settingsOpen = false;
  setLastCategory("general");
  document.documentElement.removeAttribute("data-update-notice");
});

describe("UpdateNotice", () => {
  it("stays hidden when unconfigured, idle, checking, current, or error", async () => {
    const { container } = render(UpdateNotice, { props: { mainWindow: true } });
    for (const status of ["unconfigured", "idle", "checking", "current"] as const) {
      emitUpdateState({ status });
      await tick();
      expect(container.textContent?.trim()).toBe("");
      expect(screen.queryByRole("button")).toBeNull();
    }
    emitUpdateState({ status: "error", error: { kind: "update_failed", detail: "check" } });
    await tick();
    expect(container.textContent?.trim()).toBe("");
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("shows the notice with accessible version label when available and opens Settings on About, where updates are, when clicked", async () => {
    const user = userEvent.setup();
    render(UpdateNotice, { props: { mainWindow: true } });
    emitUpdateState({ status: "available", version: "1.7.0" });
    await tick();

    const btn = screen.getByRole("button", { name: "Version 1.7.0 is available. Open updates" });
    expect(btn.textContent).toContain("Update available");
    expect(document.documentElement.hasAttribute("data-update-notice")).toBe(true);

    await user.click(btn);
    expect(ui.settingsOpen).toBe(true);
    expect(getLastCategory()).toBe("about");
  });

  it("shows progress wording while installing and restart wording after installed", async () => {
    render(UpdateNotice, { props: { mainWindow: true } });

    emitUpdateState({
      status: "installing",
      progress: { phase: "downloading", downloaded: 2_500_000, total: 5_000_000 },
    });
    await tick();
    expect(screen.getByRole("button").textContent).toContain("50%");

    emitUpdateState({
      status: "installing",
      progress: { phase: "applying", downloaded: 5_000_000, total: 5_000_000 },
    });
    await tick();
    expect(screen.getByRole("button").textContent).toMatch(/Installing|Verifying/i);

    emitUpdateState({ status: "installed" });
    await tick();
    expect(screen.getByRole("button").textContent).toMatch(/Restart/i);
  });

  it("is not rendered in non-main windows", async () => {
    const { container } = render(UpdateNotice, { props: { mainWindow: false } });
    emitUpdateState({ status: "available", version: "1.7.0" });
    await tick();
    expect(container.textContent?.trim()).toBe("");
    expect(screen.queryByRole("button")).toBeNull();
  });
});
