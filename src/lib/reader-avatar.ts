import type { Address } from "./types";

/** Up to two initials from a display name, falling back to the address local part. */
export function initials(a: Address | undefined): string {
  const source = (a?.name?.trim() || a?.email?.split("@")[0] || "").replace(/[^\p{L}\p{N}\s._-]/gu, "");
  const words = source.split(/[\s._-]+/).filter(Boolean);
  if (!words.length) return "?";
  const letters = words.length === 1 ? [...words[0]!].slice(0, 2) : [[...words[0]!][0], [...words[words.length - 1]!][0]];
  return letters.join("").toUpperCase();
}

/** Deterministic hue (0-359) per sender, so the same person always gets the same color. */
export function avatarHue(a: Address | undefined): number {
  const key = (a?.email || a?.name || "").trim().toLowerCase();
  let h = 0;
  for (const ch of key) h = (h * 31 + ch.codePointAt(0)!) >>> 0;
  return h % 360;
}
