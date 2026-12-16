// Pure helpers for the send hook: which addresses a sent message counted, and which recipients of a reply
// are not in the book yet. No IPC and no stores here, so the rules are tested on their own.
import type { Contact } from "../ipc-types.generated";
import type { Address } from "../types";

/** "Name <email>" or "email" to an address. The name is null when none was written. */
export function addressOf(entry: string): Address {
  const match = entry.match(/^(.*?)\s*<([^>]*)>\s*$/);
  if (!match) return { name: null, email: entry.trim() };
  const name = match[1].trim().replace(/^"(.*)"$/, "$1").trim();
  return { name: name || null, email: match[2].trim() };
}

/** Each address of To, Cc and Bcc once (matched without case), in that order. */
export function sentAddresses(to: readonly string[], cc: readonly string[], bcc: readonly string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const entry of [...to, ...cc, ...bcc]) {
    const email = addressOf(entry).email;
    const key = email.toLowerCase();
    if (!email || seen.has(key)) continue;
    seen.add(key);
    out.push(email);
  }
  return out;
}

/** The recipients that `known` does not match, each once; the first name written for an address is kept. */
export function unknownRecipients(recipients: readonly Address[], known: (email: string) => boolean): Address[] {
  const seen = new Set<string>();
  const out: Address[] = [];
  for (const address of recipients) {
    const key = address.email.trim().toLowerCase();
    if (!key || seen.has(key) || known(address.email)) continue;
    seen.add(key);
    out.push({ name: address.name?.trim() || null, email: address.email.trim() });
  }
  return out;
}

/** A new local contact for one address. The backend assigns the id and the uid, so both stay empty. */
export function contactFor(address: Address, now: Date): Contact {
  const name = address.name?.trim() ?? "";
  return {
    id: "",
    uid: "",
    displayName: name || address.email,
    given: null,
    family: null,
    emails: [{ label: "other", value: address.email }],
    phones: [],
    org: null,
    title: null,
    notes: null,
    hasPhoto: false,
    groups: [],
    source: { kind: "local" },
    etag: null,
    readOnly: false,
    favorite: false,
    updated: now.toISOString(),
  };
}
