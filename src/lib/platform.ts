export interface NavigatorPlatformInfo {
  userAgentData?: { platform?: string };
  platform?: string;
  userAgent?: string;
}

/**
 * Returns true when running on macOS.
 * Checks `navigator.userAgentData?.platform` first, then `navigator.platform`
 * and `navigator.userAgent`.
 */
export function isMacOS(
  nav: NavigatorPlatformInfo | undefined = typeof navigator !== "undefined" ? navigator : undefined,
): boolean {
  if (!nav) return false;
  const uadPlatform = nav.userAgentData?.platform;
  if (typeof uadPlatform === "string" && uadPlatform.length > 0) {
    return /mac/i.test(uadPlatform);
  }
  if (typeof nav.platform === "string" && nav.platform.length > 0) {
    return /mac/i.test(nav.platform);
  }
  if (typeof nav.userAgent === "string" && nav.userAgent.length > 0) {
    return /\bMacintosh\b|\bMac OS X\b/i.test(nav.userAgent);
  }
  return false;
}
