import { describe, expect, it } from "vitest";
import { base64Size, encodedSize, sizeLevel } from "./compose-size";

const MB = 1024 * 1024;
const LIMIT = 25 * MB;

describe("compose size", () => {
  it("turns over exactly where sending is refused, and warns before", () => {
    expect(sizeLevel(LIMIT + 1, LIMIT, 1)).toBe("over");
    expect(sizeLevel(LIMIT, LIMIT, 1)).toBe("near");
    expect(sizeLevel(20 * MB, LIMIT, 1)).toBe("near");
    expect(sizeLevel(20 * MB - 1, LIMIT, 1)).toBe("ok");
  });

  it("stays out of the way without attachments, but counts large inline images", () => {
    expect(sizeLevel(0, LIMIT, 0)).toBe("hidden");
    expect(sizeLevel(12 * 1024, LIMIT, 0)).toBe("hidden");
    expect(sizeLevel(2 * MB, LIMIT, 0)).toBe("ok");
    expect(sizeLevel(10, LIMIT, 1)).toBe("ok");
  });

  it("matches real base64 with line breaks, and adds the body without repeating its images", () => {
    for (const n of [0, 1, 57, 58, 1000]) {
      const lines = btoa("x".repeat(n)).match(/.{1,76}/g) ?? [];
      expect(base64Size(n)).toBe(lines.reduce((sum, line) => sum + line.length + 2, 0));
    }
    expect(encodedSize(0, "<p>ñ</p>")).toBe(9);
    expect(encodedSize(3, '<img src="data:image/png;base64,AAAA">')).toBe(6 + '<img src="">'.length);
  });
});
