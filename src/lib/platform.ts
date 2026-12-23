export type PlatformOS = "windows" | "macos" | "linux";

export interface NavigatorPlatformInfo {
  userAgentData?: { platform?: string };
  platform?: string;
  userAgent?: string;
}

/**
 * Detects the current desktop operating system from `navigator`.
 * Checks `navigator.userAgentData?.platform` first, then `navigator.platform`
 * and `navigator.userAgent`. Defaults to `"windows"` when unknown.
 */
export function detectOS(
  nav: NavigatorPlatformInfo | null | undefined = typeof navigator !== "undefined" ? navigator : undefined,
): PlatformOS {
  if (!nav) return "windows";
  const uadPlatform = nav.userAgentData?.platform;
  if (typeof uadPlatform === "string" && uadPlatform.length > 0) {
    if (/mac/i.test(uadPlatform)) return "macos";
    if (/linux/i.test(uadPlatform)) return "linux";
    if (/win/i.test(uadPlatform)) return "windows";
  }
  if (typeof nav.platform === "string" && nav.platform.length > 0) {
    if (/mac/i.test(nav.platform)) return "macos";
    if (/linux|x11/i.test(nav.platform)) return "linux";
    if (/win/i.test(nav.platform)) return "windows";
  }
  if (typeof nav.userAgent === "string" && nav.userAgent.length > 0) {
    if (/\bMacintosh\b|\bMac OS X\b/i.test(nav.userAgent)) return "macos";
    if (/\bLinux\b|\bX11\b/i.test(nav.userAgent)) return "linux";
    if (/\bWindows\b/i.test(nav.userAgent)) return "windows";
  }
  return "windows";
}

/**
 * Returns true when running on macOS.
 */
export function isMacOS(
  nav: NavigatorPlatformInfo | null | undefined = typeof navigator !== "undefined" ? navigator : undefined,
): boolean {
  return detectOS(nav) === "macos";
}
