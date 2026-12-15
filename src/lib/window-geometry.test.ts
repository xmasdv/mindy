import { describe, expect, it } from "vitest";
import { bottomClip, type WindowGeometryInput } from "./window-geometry";

function makeInput(overrides: Partial<WindowGeometryInput> = {}): WindowGeometryInput {
  return {
    innerPosition: { x: 0, y: 0 },
    innerSize: { width: 1920, height: 1032 },
    scaleFactor: 1,
    workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1032 } },
    innerHeightCss: 1032,
    devicePixelRatio: 1,
    maximized: true,
    ...overrides,
  };
}

describe("bottomClip", () => {
  it("returns 0 when the window is not maximized even if overflowing", () => {
    expect(
      bottomClip(
        makeInput({
          maximized: false,
          innerSize: { width: 1920, height: 1050 },
          innerHeightCss: 1060,
        }),
      ),
    ).toBe(0);
  });

  it("returns 0 when maximized and client + webview fit inside workArea", () => {
    expect(bottomClip(makeInput())).toBe(0);
    expect(
      bottomClip(
        makeInput({
          scaleFactor: 1.25,
          devicePixelRatio: 1.25,
          innerSize: { width: 1920, height: 1020 },
          workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1020 } },
          innerHeightCss: 816,
        }),
      ),
    ).toBe(0);
  });

  it("measures client overhang below workArea at 100%, 125%, and 150% DPI", () => {
    // 100%: 16 physical px overhang -> 16 CSS px
    expect(
      bottomClip(
        makeInput({
          scaleFactor: 1,
          devicePixelRatio: 1,
          innerSize: { width: 1920, height: 1048 },
          workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1032 } },
          innerHeightCss: 1048,
        }),
      ),
    ).toBe(16);

    // 125%: 15 physical px overhang -> 12 CSS px
    expect(
      bottomClip(
        makeInput({
          scaleFactor: 1.25,
          devicePixelRatio: 1.25,
          innerSize: { width: 1920, height: 1035 },
          workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1020 } },
          innerHeightCss: 828,
        }),
      ),
    ).toBe(12);

    // 150%: 18 physical px overhang -> 12 CSS px
    expect(
      bottomClip(
        makeInput({
          scaleFactor: 1.5,
          devicePixelRatio: 1.5,
          innerSize: { width: 1920, height: 1038 },
          workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1020 } },
          innerHeightCss: 692,
        }),
      ),
    ).toBe(12);
  });

  it("accounts for non-zero workArea.position.y and innerPosition.y", () => {
    // Secondary monitor or top taskbar: workArea starts at y = 40, height = 1000 (bottom = 1040).
    // Window starts at y = 40, height = 1015 (bottom = 1055) -> 15 physical px at 1.25 = 12 CSS px.
    expect(
      bottomClip(
        makeInput({
          innerPosition: { x: 0, y: 40 },
          innerSize: { width: 1920, height: 1015 },
          scaleFactor: 1.25,
          devicePixelRatio: 1.25,
          workArea: { position: { x: 0, y: 40 }, size: { width: 1920, height: 1000 } },
          innerHeightCss: 812,
        }),
      ),
    ).toBe(12);
  });

  it("measures clip when webview innerHeightCss * dpr exceeds client innerSize.height", () => {
    // Client fits in workArea (1020 == 1020), but webview is 700 CSS px * 1.5 = 1050 px (30px > client = 20 CSS px)
    expect(
      bottomClip(
        makeInput({
          scaleFactor: 1.5,
          devicePixelRatio: 1.5,
          innerSize: { width: 1920, height: 1020 },
          workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1020 } },
          innerHeightCss: 700,
        }),
      ),
    ).toBe(20);
  });

  it("sums client overhang and webview-over-client overhang when both occur", () => {
    // Client overhangs workArea by 15px (10 CSS px at 1.5), and webview exceeds client by 9px (6 CSS px at 1.5)
    expect(
      bottomClip(
        makeInput({
          scaleFactor: 1.5,
          devicePixelRatio: 1.5,
          innerSize: { width: 1920, height: 1035 },
          workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1020 } },
          innerHeightCss: 696, // 696 * 1.5 = 1044 -> 9px > 1035
        }),
      ),
    ).toBe(16);
  });

  it("rounds fractional CSS pixels up so nothing stays clipped", () => {
    // 16 physical px at 1.5 = 10.666... -> 11 CSS px
    expect(
      bottomClip(
        makeInput({
          scaleFactor: 1.5,
          devicePixelRatio: 1.5,
          innerSize: { width: 1920, height: 1036 },
          workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1020 } },
          innerHeightCss: 690,
        }),
      ),
    ).toBe(11);
  });

  it("returns 0 when scaleFactor is invalid", () => {
    expect(bottomClip(makeInput({ scaleFactor: 0 }))).toBe(0);
    expect(bottomClip(makeInput({ scaleFactor: -1 }))).toBe(0);
  });
});
