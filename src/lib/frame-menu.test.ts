// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import {
  allowsFrameContextMenu,
  blocksFrameContextMenu,
  frameClientPoint,
  inlineImageFromTarget,
} from "./frame-menu";

function makeImg(attrs: { src?: string | null; complete?: boolean; naturalWidth?: number }): HTMLImageElement {
  const img = document.createElement("img");
  if (attrs.src !== undefined && attrs.src !== null) img.setAttribute("src", attrs.src);
  Object.defineProperty(img, "complete", { value: attrs.complete ?? true, configurable: true });
  Object.defineProperty(img, "naturalWidth", { value: attrs.naturalWidth ?? 120, configurable: true });
  return img;
}

describe("frame-menu", () => {
  it("keeps existing text-selection and link context-menu rules", () => {
    expect(allowsFrameContextMenu("selected")).toBe(true);
    expect(allowsFrameContextMenu("   ")).toBe(false);

    const p = document.createElement("p");
    expect(blocksFrameContextMenu(p, "selected")).toBe(false);
    expect(blocksFrameContextMenu(p, "")).toBe(true);

    const a = document.createElement("a");
    a.href = "https://example.com";
    const span = document.createElement("span");
    a.appendChild(span);
    expect(blocksFrameContextMenu(span, "selected")).toBe(true);
  });

  it("detects a visible, loaded inline image, including when wrapped in a link", () => {
    const img = makeImg({ src: "data:image/png;base64,AA==", complete: true, naturalWidth: 64 });
    expect(inlineImageFromTarget(img)).toBe(img);

    const a = document.createElement("a");
    a.href = "https://example.com";
    a.appendChild(img);
    expect(inlineImageFromTarget(img)).toBe(img);
  });

  it("ignores unloaded, broken, src-less, or non-image targets", () => {
    expect(inlineImageFromTarget(null)).toBeNull();
    expect(inlineImageFromTarget(document.createElement("div"))).toBeNull();
    expect(inlineImageFromTarget(makeImg({ src: null }))).toBeNull();
    expect(inlineImageFromTarget(makeImg({ src: "" }))).toBeNull();
    expect(inlineImageFromTarget(makeImg({ src: "   " }))).toBeNull();
    expect(inlineImageFromTarget(makeImg({ src: "data:image/png;base64,AA==", complete: false, naturalWidth: 64 }))).toBeNull();
    expect(inlineImageFromTarget(makeImg({ src: "data:image/png;base64,AA==", complete: true, naturalWidth: 0 }))).toBeNull();
  });

  it("translates iframe client coordinates into parent viewport coordinates", () => {
    expect(frameClientPoint({ left: 240, top: 96 }, { clientX: 45, clientY: 30 })).toEqual({
      x: 285,
      y: 126,
    });
  });
});
