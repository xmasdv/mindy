/** Pure helpers for the trusted-senders manager (settings → privacy). */

/** Case-insensitive alphabetical order, stable for equal keys; does not mutate the input. */
export function sortSenders(emails: readonly string[]): string[] {
  return [...emails].sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase()) || a.localeCompare(b));
}

/** Entries whose email (hence domain) contains the query, case-insensitively; blank query keeps all. Sorted. */
export function filterSenders(emails: readonly string[], query: string): string[] {
  const q = query.trim().toLowerCase();
  const matches = q ? emails.filter((e) => e.toLowerCase().includes(q)) : emails;
  return sortSenders(matches);
}
