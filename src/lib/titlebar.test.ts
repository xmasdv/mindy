// @vitest-environment happy-dom
import { render, screen, within } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import caps from "../../src-tauri/capabilities/default.json";
import conf from "../../src-tauri/tauri.conf.json";
import macConf from "../../src-tauri/tauri.macos.conf.json";
import TitleBar from "./components/TitleBar.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

function stubPlatform(platform: string, userAgent = "") {
  vi.stubGlobal("navigator", { platform, userAgent });
}

afterEach(() => {
  vi.unstubAllGlobals();
  document.documentElement.removeAttribute("data-window-controls");
  document.documentElement.removeAttribute("data-traffic-lights");
});

// The component side of the integrated chrome (controls, drag regions) is tested in components/Chrome.test.ts.
describe("integrated window chrome configuration", () => {
  it("disables native decorations on the base config and enables Overlay traffic lights on macOS", () => {
    const win = conf.app.windows[0];
    expect(win.decorations).toBe(false);
    expect(win.resizable).toBe(true);

    const macWin = macConf.app.windows[0];
    expect(macWin.decorations).toBe(true);
    expect(macWin.titleBarStyle).toBe("Overlay");
    expect(macWin.hiddenTitle).toBe(true);
    expect(macWin.resizable).toBe(true);
  });

  it("grants the window permissions the controls and drag use", () => {
    for (const p of ["minimize", "toggle-maximize", "close", "start-dragging", "is-maximized", "internal-toggle-maximize"]) {
      expect(caps.permissions).toContain(`core:window:allow-${p}`);
    }
  });
});

describe("TitleBar platform behavior", () => {
  it("hides custom window controls and reserves traffic-light space on macOS", () => {
    stubPlatform("MacIntel");
    const { container, unmount } = render(TitleBar);

    expect(screen.queryByRole("toolbar", { name: "Window controls" })).toBeNull();
    expect(container.textContent?.trim()).toBe("");
    expect(document.documentElement.hasAttribute("data-traffic-lights")).toBe(true);
    expect(document.documentElement.hasAttribute("data-window-controls")).toBe(false);

    unmount();
    expect(document.documentElement.hasAttribute("data-traffic-lights")).toBe(false);
  });

  it("renders custom window controls on Windows and Linux", () => {
    for (const platform of ["Win32", "Linux x86_64"]) {
      stubPlatform(platform);
      const { unmount } = render(TitleBar);

      const bar = screen.getByRole("toolbar", { name: "Window controls" });
      const buttons = within(bar).getAllByRole("button");
      expect(buttons.map((b) => b.getAttribute("aria-label"))).toEqual(["Minimize", "Maximize", "Close"]);
      expect(document.documentElement.hasAttribute("data-window-controls")).toBe(true);
      expect(document.documentElement.hasAttribute("data-traffic-lights")).toBe(false);

      unmount();
      expect(document.documentElement.hasAttribute("data-window-controls")).toBe(false);
    }
  });

  it("prevents mouse clicks from focusing window control buttons while allowing keyboard focus", () => {
    stubPlatform("Win32");
    const { unmount } = render(TitleBar);

    const bar = screen.getByRole("toolbar", { name: "Window controls" });
    const buttons = within(bar).getAllByRole("button");
    for (const btn of buttons) {
      const mousedown = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
      btn.dispatchEvent(mousedown);
      expect(mousedown.defaultPrevented).toBe(true);
    }

    // Keyboard focus (e.g. Tab) still works when enabled.
    (buttons[1] as HTMLButtonElement).disabled = false;
    buttons[1].focus();
    expect(document.activeElement).toBe(buttons[1]);

    unmount();
  });
});
