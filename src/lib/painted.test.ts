// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { isPainted } from "./painted";

function img(parentStyle = "", ownStyle = ""): Element {
  document.body.innerHTML = `<div style="${parentStyle}"><span><img alt="Bank" style="${ownStyle}"></span></div>`;
  const el = document.querySelector("img")!;
  vi.spyOn(el, "getBoundingClientRect").mockReturnValue({ width: 20, height: 10 } as DOMRect);
  return el;
}

describe("isPainted: an image's alt text counts as link text only when the image is seen", () => {
  afterEach(() => vi.restoreAllMocks());

  it("a visible, sized image is painted", () => expect(isPainted(img())).toBe(true));

  it.each([
    ["display: none", "", "display:none"],
    ["visibility: hidden", "", "visibility:hidden"],
    ["visibility: collapse", "", "visibility:collapse"],
    ["opacity: 0 on the image", "", "opacity:0"],
    ["opacity: 0 on an ancestor", "opacity:0", ""],
    ["display: none on an ancestor", "display:none", ""],
  ])("%s hides it", (_case, parentStyle, ownStyle) => expect(isPainted(img(parentStyle, ownStyle))).toBe(false));

  it("a faint but not transparent image is painted", () => expect(isPainted(img("opacity:0.4"))).toBe(true));

  it("an image with no size is not painted", () => {
    const el = img();
    vi.spyOn(el, "getBoundingClientRect").mockReturnValue({ width: 0, height: 0 } as DOMRect);
    expect(isPainted(el)).toBe(false);
  });
});
