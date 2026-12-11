// Sender brand logos: the backend answers with a data URI or null (see
// src-tauri/src/brand_logos.rs). The backend shows a logo only for a message whose receiving
// server reported dmarc=pass for the From domain (never in Junk), so the answer belongs to a
// MESSAGE, not to a domain: the backend takes the message ref and reads its headers, and results are
// remembered per host AND message (`refKey`), so a verified message never lends its logo to a forged one.
import { api } from "./api";
import { refKey, type MessageRef } from "./types";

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

/** The logo of the sender of `message` as a data URI, or null. One backend question per host and message per session (bounded). */
export function senderLogo(email: string, message: MessageRef): Promise<string | null> {
  const domain = logoDomain(email);
  if (!domain) return Promise.resolve(null);
  const key = `${domain}\u0000${refKey(message)}`;
  let pending = known.get(key);
  if (pending) {
    known.delete(key); // re-insert: most recently used last
  } else {
    pending = api.getSenderLogo(message).catch(() => null);
  }
  known.set(key, pending);
  while (known.size > MAX_REMEMBERED) known.delete(known.keys().next().value as string);
  return pending;
}

/** Forgets what was learned this session (after the toggle or "Borrar logos guardados"). */
export function resetSenderLogos(): void {
  known.clear();
  logoState.version++;
}
