import { describe, expect, it } from "vitest";
import { isMacOS, detectOS } from "./platform";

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

describe("detectOS", () => {
  it("detects Windows, macOS, and Linux from userAgentData.platform", () => {
    expect(detectOS({ userAgentData: { platform: "Windows" } })).toBe("windows");
    expect(detectOS({ userAgentData: { platform: "macOS" } })).toBe("macos");
    expect(detectOS({ userAgentData: { platform: "Linux" } })).toBe("linux");
  });

  it("falls back to navigator.platform and userAgent", () => {
    expect(detectOS({ platform: "Win32" })).toBe("windows");
    expect(detectOS({ platform: "MacIntel" })).toBe("macos");
    expect(detectOS({ platform: "Linux x86_64" })).toBe("linux");
    expect(detectOS({ userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)" })).toBe("windows");
    expect(detectOS({ userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)" })).toBe("macos");
    expect(detectOS({ userAgent: "Mozilla/5.0 (X11; Linux x86_64)" })).toBe("linux");
  });

  it("defaults to windows when navigator info is missing", () => {
    expect(detectOS(null)).toBe("windows");
    expect(detectOS({})).toBe("windows");
  });
});
