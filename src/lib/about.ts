import pkg from "../../package.json";

export const REPO_URL = "https://github.com/xmasdv/mindy";
export const LICENSE_URL = `${REPO_URL}/blob/main/LICENSE`;
export const ISSUES_URL = `${REPO_URL}/issues/new/choose`;
export const GUIDE_URL = `${REPO_URL}/blob/main/docs/USER_GUIDE.md`;

export function releaseNotesUrl(version: string): string {
  return `${REPO_URL}/releases/tag/v${version}`;
}

/** Version shown in About: the app version in Tauri, the package.json one (or "preview") in a browser. */
export async function resolveVersion(isDesktop: boolean, read: () => Promise<string>, fallback: string | undefined = pkg.version): Promise<string> {
  if (isDesktop) {
    try {
      const v = await read();
      if (v) return v;
    } catch {
      /* fall through */
    }
  }
  return fallback || "preview";
}

/** Plain-text support info: version and platform only, nothing personal. */
export function supportInfo(version: string, nav: { userAgent?: string; platform?: string }): string {
  return ["Mindy " + version, "Platform: " + (nav.platform || "unknown"), "User agent: " + (nav.userAgent || "unknown")].join("\n");
}
