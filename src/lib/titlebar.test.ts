import conf from "../../src-tauri/tauri.conf.json?raw";
import caps from "../../src-tauri/capabilities/default.json?raw";
import sidebar from "./components/Sidebar.svelte?raw";
import list from "./components/MessageList.svelte?raw";
import reader from "./components/Reader.svelte?raw";
import titlebar from "./components/TitleBar.svelte?raw";
import { describe, expect, it } from "vitest";

const files: Record<string, string> = {
  "src-tauri/tauri.conf.json": conf,
  "src-tauri/capabilities/default.json": caps,
  "src/lib/components/TitleBar.svelte": titlebar,
  "Sidebar": sidebar,
  "MessageList": list,
  "Reader": reader,
};
const text = (p: string) => files[p]!;
const json = (p: string) => JSON.parse(text(p));

describe("integrated window chrome", () => {
  it("disables native decorations but keeps the window resizable", () => {
    const win = json("src-tauri/tauri.conf.json").app.windows[0];
    expect(win.decorations).toBe(false);
    expect(win.resizable).toBe(true);
  });
  it("grants the window permissions the controls and drag use", () => {
    const perms: string[] = json("src-tauri/capabilities/default.json").permissions;
    for (const p of ["minimize", "toggle-maximize", "close", "start-dragging", "is-maximized", "internal-toggle-maximize"]) {
      expect(perms).toContain(`core:window:allow-${p}`);
    }
  });
  it("is not a separate strip: no own bar background, no duplicated Mindy label or logo", () => {
    const src = text("src/lib/components/TitleBar.svelte");
    expect(src).not.toMatch(/Logo/);
    expect(src).not.toMatch(/>\s*Mindy\s*</);
    expect(src).toMatch(/background: transparent/);
    expect(src).not.toMatch(/nav-bg/);
  });
  it("pane headers are drag regions on empty areas only; reader space is reserved", () => {
    expect(text("Sidebar")).toContain('class="brand" data-tauri-drag-region');
    expect(text("MessageList")).toContain('<header class="toolbar" data-tauri-drag-region>');
    expect(text("Reader")).toContain('role="toolbar"');
    expect(text("Reader")).toMatch(/class="toolbar"[^>]*data-tauri-drag-region/);
    expect(text("Reader")).not.toMatch(/<button[^>]*data-tauri-drag-region/);
    const src = text("src/lib/components/TitleBar.svelte");
    expect(src).not.toContain("startDragging");
    expect(src).toMatch(/\.reader > \.toolbar[^}]*padding-inline-end/);
  });
  it("renders the controls inert in the browser preview", () => {
    expect(text("src/lib/components/TitleBar.svelte")).toContain("disabled={!isTauri}");
  });
  it("close turns red on hover and labels are localized", () => {
    const src = text("src/lib/components/TitleBar.svelte");
    expect(src).toMatch(/\.close:hover \{ background: var\(--window-close-bg\)/);
    expect(src).toContain('tr("Minimize", "Minimizar")');
    expect(src).toContain('tr("Close", "Cerrar")');
  });
});
