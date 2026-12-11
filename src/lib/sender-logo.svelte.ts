// Sender brand logos: the backend answers with a data URI or null (see
// src-tauri/src/brand_logos.rs). Results are remembered per registrable domain
// for the session so a list of 200 rows asks about each domain once.
import { api } from "./api";

/**
 * Memory key of an address: its lowercase host name, or null when it cannot be a public host.
 * Not reduced to a registrable domain: that needs the public suffix list (tenant.github.io is
 * its own registrant), which only the backend has. The backend dedupes and caches per domain.
 */
export function logoDomain(addressOrHost: string): string | null {
  const text = addressOrHost.trim().replace(/^<|>$/g, "");
  const host = (text.includes("@") ? text.slice(text.lastIndexOf("@") + 1) : text).trim().replace(/\.$/, "").toLowerCase();
  if (!host || host.length > 253 || !/^[a-z0-9.-]+$/.test(host)) return null;
  const labels = host.split(".");
  if (labels.length < 2 || labels.some((l) => !l || l.length > 63 || l.startsWith("-") || l.endsWith("-"))) return null;
  if (/^\d+$/.test(labels[labels.length - 1])) return null;
  return host;
}

/** Most hosts remembered per session; the least recently used are forgotten first. */
export const MAX_REMEMBERED = 500;

const known = new Map<string, Promise<string | null>>();

/** Bumped when the setting changes or the cache is erased, so avatars ask again. */
export const logoState = $state({ version: 0 });

/** The sender's logo as a data URI, or null. One backend question per host per session (bounded). */
export function senderLogo(email: string): Promise<string | null> {
  const domain = logoDomain(email);
  if (!domain) return Promise.resolve(null);
  let pending = known.get(domain);
  if (pending) {
    known.delete(domain); // re-insert: most recently used last
  } else {
    pending = api.getSenderLogo(email).catch(() => null);
  }
  known.set(domain, pending);
  while (known.size > MAX_REMEMBERED) known.delete(known.keys().next().value as string);
  return pending;
}

/** Forgets what was learned this session (after the toggle or "Borrar logos guardados"). */
export function resetSenderLogos(): void {
  known.clear();
  logoState.version++;
}
