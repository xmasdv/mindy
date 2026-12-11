// Deprecated shim: the list and the reader share src/lib/avatar.ts.
// `avatarHue` only remains for callers that still tint with hsl(); it derives from the shared color.
import { avatarColor, initials as sharedInitials } from "./avatar";
import type { Address } from "./types";

export const initials = (a: Address | undefined): string => sharedInitials(a);

/** Hue (0-359) of the shared avatar color for this sender. */
export function avatarHue(a: Address | undefined): number {
  const hex = avatarColor((a?.email || a?.name || "").trim());
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const max = Math.max(r, g, b), min = Math.min(r, g, b), d = max - min;
  if (!d) return 0;
  const h = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return Math.round((h * 60 + 360) % 360) % 360;
}
