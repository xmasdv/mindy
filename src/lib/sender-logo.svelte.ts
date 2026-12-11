// Sender brand logos: the backend answers with a data URI or null (see src-tauri/src/brand_logos.rs).
// The verdict "this sender is who it claims" is computed ONCE, when the list is fetched (`senderVerified`
// on the row), so the interface asks only for verified rows, only when they are on screen, and the
// answer belongs to the sender's DOMAIN: one question per domain per session. The backend alone decides
// what a domain is and whether an address is usable (it does no mail-server access to answer).
import { api } from "./api";

/** Most domains remembered per session; the least recently used are forgotten first. */
export const MAX_REMEMBERED = 500;

// Plain on purpose: avatars call `senderLogo` inside effects, and a reactive map read and written there would loop.
// eslint-disable-next-line svelte/prefer-svelte-reactivity -- a cache that effects read and write must not be reactive
const known = new Map<string, Promise<string | null>>();

/** Bumped when the setting changes or the cache is erased, so avatars ask again. */
export const logoState = $state({ version: 0 });

/** The part after the last `@`, lowercased: the memory key. Nothing is validated here. */
const domainOf = (email: string) => email.slice(email.lastIndexOf("@") + 1).trim().toLowerCase();

/** The logo of a verified sender's domain as a data URI, or null. One backend question per domain per session (bounded). */
export function senderLogo(email: string): Promise<string | null> {
  const key = domainOf(email);
  let pending = known.get(key);
  if (pending) {
    known.delete(key); // re-insert: most recently used last
  } else {
    pending = api.getSenderLogo(email).catch(() => null);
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
