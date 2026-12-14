import { describe, expect, it } from "vitest";
import { isMacOS } from "./platform";

describe("isMacOS", () => {
  it("detects macOS from userAgentData.platform", () => {
    expect(isMacOS({ userAgentData: { platform: "macOS" }, platform: "Linux x86_64" })).toBe(true);
    expect(isMacOS({ userAgentData: { platform: "Windows" }, platform: "MacIntel" })).toBe(false);
    expect(isMacOS({ userAgentData: { platform: "Linux" } })).toBe(false);
  });

  it("falls back to navigator.platform when userAgentData.platform is absent", () => {
    expect(isMacOS({ platform: "MacIntel" })).toBe(true);
    expect(isMacOS({ platform: "MacARM64" })).toBe(true);
    expect(isMacOS({ platform: "Win32" })).toBe(false);
    expect(isMacOS({ platform: "Linux x86_64" })).toBe(false);
  });

  it("falls back to navigator.userAgent when platform fields are empty", () => {
    expect(isMacOS({ userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)" })).toBe(true);
    expect(isMacOS({ userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)" })).toBe(false);
    expect(isMacOS({ userAgent: "Mozilla/5.0 (X11; Linux x86_64)" })).toBe(false);
  });

  it("returns false when navigator info is missing or empty", () => {
    expect(isMacOS(undefined)).toBe(false);
    expect(isMacOS({})).toBe(false);
  });
});
