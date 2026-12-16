import { formatAddressList, isValidEmail } from "./format";
import type { Address } from "./types";

/** Locate the comma-separated entry containing the caret, respecting quoted names. */
export function recipientRange(value: string, cursor: number): [number, number] {
  let start = 0, quoted = false, angle = false, escaped = false;
  for (let i = 0; i < value.length; i++) {
    const ch = value[i];
    if (escaped) { escaped = false; continue; }
    if (quoted && ch === "\\") { escaped = true; continue; }
    if (ch === '"') quoted = !quoted;
    else if (!quoted && ch === "<") angle = true;
    else if (!quoted && ch === ">") angle = false;
    else if (!quoted && !angle && (ch === "," || ch === ";" || ch === "\n")) {
      if (i >= cursor) return [start, i];
      start = i + 1;
    }
  }
  return [start, value.length];
}

export function filterSuggestions(addresses: Address[], query: string): Address[] {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const seen = new Set<string>();
  return addresses.filter((address) => {
    const email = address.email.trim().toLowerCase();
    if (!isValidEmail(email) || seen.has(email)) return false;
    seen.add(email);
    return email.includes(q) || (address.name ?? "").toLowerCase().includes(q);
  });
}

export function suggestionsForAccount(memory: Record<string, Address[]>, accountId: string, query: string): Address[] {
  return filterSuggestions(Object.hasOwn(memory, accountId) ? memory[accountId] : [], query);
}

/** Inserts one address in place of the entry under the caret. */
export function insertSuggestion(value: string, cursor: number, address: Address): { value: string; cursor: number } {
  return insertAddresses(value, cursor, [address]);
}

/** Inserts several addresses (a group's members) in place of the entry under the caret. */
export function insertAddresses(value: string, cursor: number, addresses: Address[]): { value: string; cursor: number } {
  const [start, end] = recipientRange(value, cursor);
  const leading = value.slice(start, end).match(/^\s*/)?.[0] ?? "";
  const trailing = value.slice(start, end).match(/\s*$/)?.[0] ?? "";
  const replacement = leading + formatAddressList(addresses);
  return { value: value.slice(0, start) + replacement + trailing + value.slice(end), cursor: start + replacement.length };
}
