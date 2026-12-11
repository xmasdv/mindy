// Sender brand logos: the backend answers with a data URI or null (see
// src-tauri/src/brand_logos.rs). Results are remembered per registrable domain
// for the session so a list of 200 rows asks about each domain once.
import { api } from "./api";

/** Second-level labels under a two-letter country code (mirrors the backend list). */
const CC_SECOND_LEVEL = new Set(["com", "co", "org", "net", "gov", "gob", "edu", "ac", "or", "ne", "go", "mil", "nom"]);

/** Registrable domain of an address or host (mail.github.com -> github.com); null when unusable. */
export function logoDomain(addressOrHost: string): string | null {
  const text = addressOrHost.trim().replace(/^<|>$/g, "");
  const host = (text.includes("@") ? text.slice(text.lastIndexOf("@") + 1) : text).trim().replace(/\.$/, "").toLowerCase();
  if (!host || host.length > 253 || !/^[a-z0-9.-]+$/.test(host)) return null;
  const labels = host.split(".");
  if (labels.length < 2 || labels.some((l) => !l || l.length > 63 || l.startsWith("-") || l.endsWith("-"))) return null;
  const tld = labels[labels.length - 1];
  if (/^\d+$/.test(tld)) return null;
  const keep = labels.length >= 3 && tld.length === 2 && CC_SECOND_LEVEL.has(labels[labels.length - 2]) ? 3 : 2;
  return labels.slice(-keep).join(".");
}

const known = new Map<string, Promise<string | null>>();

/** Bumped when the setting changes or the cache is erased, so avatars ask again. */
export const logoState = $state({ version: 0 });

/** The sender's logo as a data URI, or null. One backend question per domain per session. */
export function senderLogo(email: string): Promise<string | null> {
  const domain = logoDomain(email);
  if (!domain) return Promise.resolve(null);
  let pending = known.get(domain);
  if (!pending) {
    pending = api.getSenderLogo(email).catch(() => null);
    known.set(domain, pending);
  }
  return pending;
}

/** Forgets what was learned this session (after the toggle or "Borrar logos guardados"). */
export function resetSenderLogos(): void {
  known.clear();
  logoState.version++;
}
