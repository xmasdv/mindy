// Provider detection from the IMAP host. Pure and offline: icons are drawn locally.
export type Provider = "gmail" | "outlook" | "generic";

const GMAIL = ["gmail.com", "googlemail.com"];
const OUTLOOK = ["outlook.com", "office365.com", "hotmail.com", "live.com", "outlook.office365.com"];

function matches(host: string, domains: string[]): boolean {
  return domains.some((d) => host === d || host.endsWith(`.${d}`));
}

/** Provider style for an IMAP server host (case-insensitive; anything unknown is generic). */
export function providerOf(host: string | null | undefined): Provider {
  const h = (host ?? "").trim().toLowerCase().replace(/\.$/, "");
  if (matches(h, GMAIL)) return "gmail";
  if (matches(h, OUTLOOK)) return "outlook";
  return "generic";
}

const HUES = [174, 212, 262, 330, 24, 48, 142, 196];

/** A stable accent color for an account id, used by the generic icon. */
export function accountColor(id: string): string {
  let hash = 0;
  for (const ch of id) hash = (hash * 31 + ch.charCodeAt(0)) >>> 0;
  return `hsl(${HUES[hash % HUES.length]} 55% 45%)`;
}
