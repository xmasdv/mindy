// Address-book search and recipient ranking. Pure: no store, no DOM, no IPC.
// Matching ignores case and accents ("ana" finds "Ana", "nunez" finds "Núñez"). Notes are not searched.
import type { AddressBook, Contact, Group } from "../ipc-types.generated";
import { isValidEmail } from "../format";
import type { Address } from "../types";

/** Lowercase, without accents: the form both the query and the fields are compared in. */
export function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().trim();
}

const GENERIC_SENDER_NAMES = new Set([
  "no reply",
  "do not reply",
  "customer service",
  "customer support",
  "atencion al cliente",
  "servicio al cliente",
  "mesa de ayuda",
  "help desk",
  "support team",
  "equipo de soporte",
]);

function normalizePersonPhrase(raw: string): string | null {
  const cleaned = fold(raw.replace(/^["'\s]+|["'\s]+$/g, ""))
    .replace(/[^\p{L}\p{N}\s]+/gu, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (!cleaned || GENERIC_SENDER_NAMES.has(cleaned)) return null;
  const tokens = cleaned.split(" ").filter(Boolean);
  // Require at least two real words so single first names or generic labels ("Info", "Carlos") never false-match.
  if (tokens.length < 2 || tokens.filter((word) => word.length >= 2).length < 2) return null;
  return cleaned;
}

/** Normalized full-name forms for a person header or contact name, including "Last, First" swapped to "First Last". */
export function normalizedPersonNameVariants(raw: string | null | undefined): string[] {
  if (!raw) return [];
  const trimmed = raw.trim().replace(/^["']+|["']+$/g, "").trim();
  if (!trimmed || trimmed.includes("@")) return [];
  const variants = new Set<string>();
  const direct = normalizePersonPhrase(trimmed);
  if (direct) variants.add(direct);
  const commaParts = trimmed.split(",").map((part) => part.trim()).filter(Boolean);
  if (commaParts.length === 2) {
    const swapped = normalizePersonPhrase(`${commaParts[1]} ${commaParts[0]}`);
    if (swapped) variants.add(swapped);
  }
  return [...variants];
}

/** Normalized full-name keys a contact can match on: its display name plus given + family when both are filled. */
export function contactNameKeys(contact: Contact): string[] {
  const keys = new Set<string>(normalizedPersonNameVariants(contact.displayName));
  if (contact.given?.trim() && contact.family?.trim()) {
    for (const variant of normalizedPersonNameVariants(`${contact.given} ${contact.family}`)) keys.add(variant);
  }
  return [...keys];
}

/** Existing contacts whose normalized full name matches `name` (empty for single-word, generic, or email-like names). */
export function findNameMatches(contacts: readonly Contact[], name: string | null | undefined): Contact[] {
  const variants = normalizedPersonNameVariants(name);
  if (!variants.length) return [];
  const wanted = new Set(variants);
  return contacts.filter((contact) => contactNameKeys(contact).some((key) => wanted.has(key)));
}

/** The fields a contact is found by: name, organisation and every address and phone. */
function searchFields(contact: Contact): string[] {
  return [contact.displayName, contact.given, contact.family, contact.org, ...contact.emails.map((e) => e.value), ...contact.phones.map((p) => p.value)]
    .filter((field): field is string => !!field)
    .map(fold);
}

export function contactMatches(contact: Contact, query: string): boolean {
  const q = fold(query);
  return !q || searchFields(contact).some((field) => field.includes(q));
}

const collator = new Intl.Collator("es", { sensitivity: "base", numeric: true });

/** 0: the name starts with the query; 1: a word of the name does; 2: another field matches. */
function nameRank(contact: Contact, q: string): number {
  const name = fold(contact.displayName);
  if (name.startsWith(q)) return 0;
  return name.split(/\s+/).some((word) => word.startsWith(q)) ? 1 : 2;
}

/** The address-book list: best matches first while typing; by name when the query is empty. */
export function searchContacts(contacts: Contact[], query: string): Contact[] {
  const q = fold(query);
  return contacts
    .filter((contact) => contactMatches(contact, q))
    .sort((a, b) => (q ? nameRank(a, q) - nameRank(b, q) : 0) || collator.compare(a.displayName, b.displayName));
}

/** Up to two letters for an avatar: first and last word of the name, else the first letter of the fallback. */
export function initialsOf(name: string, fallback: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  const letters = words.length >= 2 ? `${words[0][0]}${words[words.length - 1][0]}` : (words[0]?.[0] ?? fallback.trim()[0] ?? "?");
  return letters.toLocaleUpperCase();
}

/** The address a contact is written to by default: its first address, if any. */
export function primaryAddress(contact: Contact): Address | null {
  const email = contact.emails[0]?.value.trim();
  return email ? { name: contact.displayName, email } : null;
}

/**
 * The address a search result shows: the principal one, unless the query matched only a secondary address (then
 * that one, so the person found by it is recognisable). A name match keeps the principal address.
 */
export function matchedAddress(contact: Contact, query: string): Address | null {
  const principal = primaryAddress(contact);
  const q = fold(query);
  if (!principal || !q || fold(contact.displayName).includes(q) || fold(principal.email).includes(q)) return principal;
  const hit = contact.emails.find((entry) => entry.value.trim() && fold(entry.value).includes(q));
  return hit ? { name: contact.displayName, email: hit.value.trim() } : principal;
}

/** The rows whose subject or sender (name or address) contains the query, accent-insensitive. Used on rows already loaded. */
export function matchingRows<T extends { subject: string; from: Address[] }>(rows: T[], query: string): T[] {
  const q = fold(query);
  if (!q) return [];
  return rows.filter((row) => fold(row.subject).includes(q) || row.from.some((a) => fold(`${a.name ?? ""} ${a.email}`).includes(q)));
}

/** Every member of a group that has an address, as recipients. */
export function groupAddresses(book: AddressBook, group: Group): Address[] {
  return group.members
    .map((id) => book.contacts.find((c) => c.id === id))
    .map((c) => (c ? primaryAddress(c) : null))
    .filter((a): a is Address => a !== null);
}

export type Suggestion =
  | { kind: "contact"; address: Address }
  | { kind: "group"; group: Group; members: Address[] }
  | { kind: "recent"; address: Address };

interface Ranked {
  suggestion: Suggestion;
  prefix: number; // 0 when the address or name starts with the query
  source: number; // contact before group before recent
  sent: number;
  last: number;
  name: string;
}

/**
 * Recipient rows for a typed fragment, best first: address-book addresses (prefix matches first, then
 * frequency, then the last write, then name), groups by name, then session-only recent addresses.
 * An address appears once, from the first source that has it.
 */
export function rankRecipients(book: AddressBook, query: string, recent: Address[]): Suggestion[] {
  const q = fold(query);
  if (!q) return [];
  const rows: Ranked[] = [];
  const seen = new Set<string>();

  for (const contact of book.contacts) {
    const name = fold(contact.displayName);
    for (const entry of contact.emails) {
      const email = entry.value.trim().toLowerCase();
      if (!isValidEmail(email) || seen.has(email)) continue;
      if (!email.includes(q) && !name.includes(q)) continue;
      seen.add(email);
      const freq = book.frequency[email];
      rows.push({
        suggestion: { kind: "contact", address: { name: contact.displayName, email } },
        prefix: email.startsWith(q) || name.startsWith(q) ? 0 : 1,
        source: 0,
        sent: freq?.sent ?? 0,
        last: Date.parse(freq?.last ?? "") || 0,
        name: contact.displayName,
      });
    }
  }

  for (const group of book.groups) {
    const name = fold(group.name);
    if (!name.includes(q)) continue;
    rows.push({ suggestion: { kind: "group", group, members: groupAddresses(book, group) }, prefix: name.startsWith(q) ? 0 : 1, source: 1, sent: 0, last: 0, name: group.name });
  }

  for (const address of recent) {
    const email = address.email.trim().toLowerCase();
    if (!isValidEmail(email) || seen.has(email)) continue;
    const name = fold(address.name ?? "");
    if (!email.includes(q) && !name.includes(q)) continue;
    seen.add(email);
    rows.push({ suggestion: { kind: "recent", address }, prefix: email.startsWith(q) || name.startsWith(q) ? 0 : 1, source: 2, sent: 0, last: 0, name: address.name ?? email });
  }

  return rows
    .sort((a, b) => a.prefix - b.prefix || a.source - b.source || b.sent - a.sent || b.last - a.last || collator.compare(a.name, b.name))
    .map((row) => row.suggestion);
}
