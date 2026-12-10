// Deterministic avatar and account colors. Pure and offline: nothing is fetched.
import type { Address } from "./types";

/** Mid-tone hues that keep white text readable in light and dark themes. */
const PALETTE = [
  "#0a7f7d", "#3b6fd4", "#8a4fd0", "#c2417a", "#c4572b", "#a1740c",
  "#4f8a1e", "#1f8a5b", "#2a7fa8", "#6b5bd2", "#b13e3e", "#5f6f7e",
];

/** FNV-1a, 32 bit. Stable across runs and platforms. */
export function hashString(value: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < value.length; i++) {
    h ^= value.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h >>> 0;
}

function colorFor(key: string): string {
  return PALETTE[hashString(key.trim().toLowerCase()) % PALETTE.length];
}

/** Background color for a sender, from the address (case-insensitive). */
export function avatarColor(email: string): string {
  return colorFor(email);
}

/** Marker color for an account, from its id. Also used by the sidebar. */
export function accountColor(accountId: string): string {
  return colorFor("account:" + accountId);
}

/** One or two uppercase letters: first and last word of the name, else the address. */
export function initials(address: Pick<Address, "name" | "email"> | undefined): string {
  if (!address) return "?";
  const fromName = (address.name ?? "").replace(/["<>()]/g, " ");
  const source = fromName.trim() || address.email.split("@")[0].replace(/[._+-]+/g, " ");
  const words = source.split(/\s+/).map((w) => Array.from(w).find((c) => /[\p{L}\p{N}]/u.test(c)) ?? "").filter(Boolean);
  if (!words.length) return "?";
  const letters = words.length === 1 ? words[0] : words[0] + words[words.length - 1];
  return letters.toLocaleUpperCase();
}
