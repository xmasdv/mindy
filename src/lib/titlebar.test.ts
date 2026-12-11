import conf from "../../src-tauri/tauri.conf.json";
import caps from "../../src-tauri/capabilities/default.json";
import { describe, expect, it } from "vitest";

// The component side of the integrated chrome (controls, drag regions) is tested in components/Chrome.test.ts.
describe("integrated window chrome configuration", () => {
  it("disables native decorations but keeps the window resizable", () => {
    const win = conf.app.windows[0];
    expect(win.decorations).toBe(false);
    expect(win.resizable).toBe(true);
  });
  it("grants the window permissions the controls and drag use", () => {
    for (const p of ["minimize", "toggle-maximize", "close", "start-dragging", "is-maximized", "internal-toggle-maximize"]) {
      expect(caps.permissions).toContain(`core:window:allow-${p}`);
    }
  });
});
