// @vitest-environment happy-dom
import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
vi.mock("#lib/api", () => ({ isTauri: true }));

const minimize = vi.fn(async () => {});
const fail = () => Promise.reject(new Error("Unknown command"));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    isMaximized: async () => false,
    onResized: async () => () => {},
    innerPosition: fail,
    innerSize: fail,
    scaleFactor: fail,
    minimize,
    toggleMaximize: async () => {},
    close: async () => {},
  }),
  currentMonitor: fail,
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null }));

import TitleBar from "./components/TitleBar.svelte";

afterEach(() => {
  vi.unstubAllGlobals();
  document.documentElement.removeAttribute("data-window-controls");
  document.documentElement.style.removeProperty("--window-clip-bottom");
});

describe("TitleBar window geometry", () => {
  it("keeps the window controls working and the layout full height when the geometry measure fails", async () => {
    vi.stubGlobal("navigator", { platform: "Win32", userAgent: "" });
    const { unmount } = render(TitleBar);

    const button = screen.getByRole("button", { name: "Minimize" });
    await vi.waitFor(async () => {
      await fireEvent.click(button);
      expect(minimize).toHaveBeenCalled();
    });
    expect(document.documentElement.style.getPropertyValue("--window-clip-bottom")).toBe("");
    unmount();
  });
});
