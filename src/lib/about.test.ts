import { describe, expect, it } from "vitest";
import { releaseNotesUrl, resolveVersion, supportInfo } from "./about";

describe("about", () => {
  it("uses the runtime version in the desktop app", async () => {
    expect(await resolveVersion(true, async () => "9.9.9", "0.0.1")).toBe("9.9.9");
  });
  it("falls back to the package version in preview", async () => {
    expect(await resolveVersion(false, async () => "9.9.9", "0.1.4")).toBe("0.1.4");
  });
  it("falls back to 'preview' without any version", async () => {
    expect(await resolveVersion(false, async () => "", "")).toBe("preview");
  });
  it("falls back when the desktop call fails", async () => {
    expect(await resolveVersion(true, async () => { throw new Error("x"); }, "")).toBe("preview");
  });
  it("builds release notes and support info", () => {
    expect(releaseNotesUrl("0.1.4")).toBe("https://github.com/xmasdv/mindy/releases/tag/v0.1.4");
    expect(supportInfo("0.1.4", { userAgent: "UA", platform: "Win32" })).toBe("Mindy 0.1.4\nPlatform: Win32\nUser agent: UA");
  });
});
