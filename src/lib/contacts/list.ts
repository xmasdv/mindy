// The address-book list: sections (favourites, frequent, A–Z), an accent-insensitive sort, and the
// highlight of the text a search matched. Pure: no store, no DOM, no IPC.
import type { Contact, Frequency } from "../ipc-types.generated";
import type { VirtualItem } from "../virtual-list";
import { fold } from "./rank";

export interface ListSection {
  /** "favorites", "frequent" or the letter ("A"–"Z", "#") of a letter section. Stable: used as the list key. */
  key: string;
  kind: "favorites" | "frequent" | "letter";
  rows: Contact[];
}

/** How many people the "Frequent" group shows at most. */
export const FREQUENT_LIMIT = 5;

const collator = new Intl.Collator("es", { sensitivity: "base", numeric: true });

/** Messages sent to a contact: the highest count among its addresses (the book counts per address). */
export function sentTo(contact: Contact, frequency: Record<string, Frequency>): number {
  let most = 0;
  for (const entry of contact.emails) {
    const sent = frequency[entry.value.trim().toLowerCase()]?.sent ?? 0;
    if (sent > most) most = sent;
  }
  return most;
}

/** The sticky letter of a name: its first letter with the accent folded ("Núñez" is N), or "#" for anything else. */
export function letterOf(name: string): string {
  const first = fold(name).charAt(0).toUpperCase();
  return first.length === 1 && first >= "A" && first <= "Z" ? first : "#";
}

/**
 * The list's sections in order: Favourites (by name), Frequent (the most-written people, not ordered by name),
 * then one section per letter A–Z with "#" last. Favourites and frequent people are listed again under their
 * letter, as the other mail clients do: the top sections are shortcuts, not a move.
 */
export function listSections(contacts: Contact[], options: { favorites: readonly string[]; frequency: Record<string, Frequency> }): ListSection[] {
  const byName = (a: Contact, b: Contact) => collator.compare(a.displayName, b.displayName);
  const sorted = [...contacts].sort(byName);
  const starred = new Set(options.favorites);
  const sections: ListSection[] = [];

  const favorites = sorted.filter((c) => starred.has(c.id));
  if (favorites.length) sections.push({ key: "favorites", kind: "favorites", rows: favorites });

  const frequent = sorted
    .map((contact) => ({ contact, sent: sentTo(contact, options.frequency) }))
    .filter((row) => row.sent > 0)
    .sort((a, b) => b.sent - a.sent || byName(a.contact, b.contact))
    .slice(0, FREQUENT_LIMIT)
    .map((row) => row.contact);
  if (frequent.length) sections.push({ key: "frequent", kind: "frequent", rows: frequent });

  const letters = new Map<string, Contact[]>();
  for (const contact of sorted) {
    const key = letterOf(contact.displayName || contact.emails[0]?.value || "");
    const rows = letters.get(key);
    if (rows) rows.push(contact);
    else letters.set(key, [contact]);
  }
  const keys = [...letters.keys()].sort((a, b) => (a === "#" ? 1 : b === "#" ? -1 : a.localeCompare(b)));
  for (const key of keys) sections.push({ key, kind: "letter", rows: letters.get(key) ?? [] });
  return sections;
}

/**
 * Flattens contact sections into virtual-list items. Row keys include the section key because a favourite or
 * frequent contact also appears under its letter section.
 */
export function flattenSections(sections: readonly ListSection[], titleOf: (section: ListSection) => string): VirtualItem<Contact>[] {
  const items: VirtualItem<Contact>[] = [];
  let rowIndex = 0;
  for (const section of sections) {
    items.push({ kind: "group", key: `group:${section.key}`, label: titleOf(section) });
    for (const row of section.rows) {
      rowIndex += 1;
      items.push({ kind: "row", key: `row:${section.key}:${row.id}`, row, rowIndex });
    }
  }
  return items;
}

export interface Segment {
  text: string;
  hit: boolean;
}

/**
 * The text split where the query matches (case- and accent-insensitive; every match, not only the first).
 * The pieces join back to the original text, so the view can wrap the hits in a `<mark>` without changing it.
 */
export function highlightSegments(text: string, query: string): Segment[] {
  const q = fold(query);
  if (!q) return [{ text, hit: false }];
  // Fold character by character and remember where each folded unit sits in the original text.
  let folded = "";
  const starts: number[] = [];
  const ends: number[] = [];
  let index = 0;
  for (const ch of text) {
    const piece = ch.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
    for (let k = 0; k < piece.length; k++) {
      starts.push(index);
      ends.push(index + ch.length);
    }
    folded += piece;
    index += ch.length;
  }

  const segments: Segment[] = [];
  let cursor = 0; // in the original text
  let from = 0; // in the folded text
  for (let at = folded.indexOf(q, from); at !== -1; at = folded.indexOf(q, from)) {
    const start = starts[at];
    const end = ends[at + q.length - 1];
    if (start > cursor) segments.push({ text: text.slice(cursor, start), hit: false });
    segments.push({ text: text.slice(start, end), hit: true });
    cursor = end;
    from = at + q.length;
  }
  if (cursor < text.length) segments.push({ text: text.slice(cursor), hit: false });
  return segments.length ? segments : [{ text, hit: false }];
}

export interface MailLike {
  id: string;
  subject: string;
  from: { name: string | null; email: string }[];
  date?: string | null;
}

/** The newest messages a person sent (`from`) among those already loaded, newest first. */
export function recentFrom<T extends MailLike>(messages: readonly T[], email: string, limit = 3): T[] {
  const who = email.trim().toLowerCase();
  if (!who) return [];
  return messages
    .filter((m) => m.from.some((a) => a.email.trim().toLowerCase() === who))
    .sort((a, b) => (Date.parse(b.date ?? "") || 0) - (Date.parse(a.date ?? "") || 0))
    .slice(0, limit);
}
