import { describe, expect, it } from "vitest";
import { applyZoomAction, clampZoom, loadZoom, saveZoom, zoomKeyAction, zoomWheelAction } from "./reader-zoom";

describe("clampZoom", () => {
  it("clamps to 50..300", () => {
    expect(clampZoom(10)).toBe(50);
    expect(clampZoom(900)).toBe(300);
  });
  it("snaps to 10% steps", () => {
    expect(clampZoom(104)).toBe(100);
    expect(clampZoom(116)).toBe(120);
  });
  it("falls back to 100 for NaN", () => {
    expect(clampZoom(NaN)).toBe(100);
  });
});

describe("applyZoomAction", () => {
  it("steps by 10", () => {
    expect(applyZoomAction(100, "in")).toBe(110);
    expect(applyZoomAction(100, "out")).toBe(90);
  });
  it("stops at the limits", () => {
    expect(applyZoomAction(300, "in")).toBe(300);
    expect(applyZoomAction(50, "out")).toBe(50);
  });
  it("resets", () => {
    expect(applyZoomAction(170, "reset")).toBe(100);
  });
});

describe("zoomKeyAction", () => {
  it("maps ctrl keys", () => {
    expect(zoomKeyAction({ key: "+", ctrlKey: true })).toBe("in");
    expect(zoomKeyAction({ key: "=", ctrlKey: true })).toBe("in");
    expect(zoomKeyAction({ key: "-", ctrlKey: true })).toBe("out");
    expect(zoomKeyAction({ key: "0", ctrlKey: true })).toBe("reset");
  });
  it("ignores keys without ctrl, with alt, or unrelated", () => {
    expect(zoomKeyAction({ key: "+", ctrlKey: false })).toBeNull();
    expect(zoomKeyAction({ key: "-", ctrlKey: true, altKey: true })).toBeNull();
    expect(zoomKeyAction({ key: "a", ctrlKey: true })).toBeNull();
  });
});

describe("zoomWheelAction", () => {
  it("needs ctrl", () => {
    expect(zoomWheelAction({ deltaY: -100, ctrlKey: false })).toBeNull();
  });
  it("up zooms in, down zooms out", () => {
    expect(zoomWheelAction({ deltaY: -100, ctrlKey: true })).toBe("in");
    expect(zoomWheelAction({ deltaY: 100, ctrlKey: true })).toBe("out");
    expect(zoomWheelAction({ deltaY: 0, ctrlKey: true })).toBeNull();
  });
});

describe("persistence", () => {
  it("round-trips and clamps", () => {
    const m = new Map<string, string>();
    const s = { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
    expect(loadZoom(s)).toBe(100);
    saveZoom(130, s);
    expect(loadZoom(s)).toBe(130);
    m.set("mindy.readerZoom", "9999");
    expect(loadZoom(s)).toBe(300);
  });
});
