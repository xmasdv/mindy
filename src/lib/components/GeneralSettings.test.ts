// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { tick } from "svelte";

const mockPlatform = vi.hoisted(() => ({ os: "windows" as "windows" | "macos" | "linux" }));

vi.mock("#lib/platform", async (importOriginal) => {
  const actual = await importOriginal<typeof import("#lib/platform")>();
  return {
    ...actual,
    detectOS: () => mockPlatform.os,
    isMacOS: () => mockPlatform.os === "macos",
  };
});

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const { default: GeneralSettings } = await import("./GeneralSettings.svelte");

afterEach(cleanup);

describe("GeneralSettings OS-aware labels", () => {
  it("shows Windows wording on Windows", async () => {
    mockPlatform.os = "windows";
    render(GeneralSettings);
    await tick();

    expect(screen.getByText("Start with Windows")).toBeTruthy();
    expect(screen.getByText("Mindy starts minimized in the tray when you sign in to Windows.")).toBeTruthy();
    expect(screen.getByText("Keep Mindy in the tray when closed")).toBeTruthy();
    expect(screen.getByText("Show counter on the taskbar")).toBeTruthy();
  });

  it("shows macOS wording on macOS", async () => {
    mockPlatform.os = "macos";
    render(GeneralSettings);
    await tick();

    expect(screen.getByText("Start when you log in to your Mac")).toBeTruthy();
    expect(screen.getByText("Mindy starts minimized in the menu bar when you log in to your Mac.")).toBeTruthy();
    expect(screen.getByText("Keep Mindy in the menu bar when closed")).toBeTruthy();
    expect(screen.getByText("Show counter on the Dock")).toBeTruthy();
    expect(screen.queryByText(/Windows/)).toBeNull();
  });

  it("shows Linux wording without a taskbar badge on Linux", async () => {
    mockPlatform.os = "linux";
    render(GeneralSettings);
    await tick();

    expect(screen.getByText("Start when you log in")).toBeTruthy();
    expect(screen.getByText("Mindy starts automatically when you log in.")).toBeTruthy();
    expect(screen.getByText("Keep Mindy running when closed")).toBeTruthy();
    expect(screen.queryByText("Show counter on the taskbar")).toBeNull();
    expect(screen.queryByText("Show counter on the Dock")).toBeNull();
    expect(screen.queryByText(/Windows/)).toBeNull();
  });
});
