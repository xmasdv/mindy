// Pure helpers mapping backend SenderState to i18n keys/params and list marker visibility.
// No string literals for user-visible copy: every message travels through i18n keys.
import type { SenderState } from "./types";

export type SenderBadgeView =
  | { kind: "verified"; key: "auth.verified"; params: { domain: string } }
  | { kind: "unverified"; key: "auth.unverified"; params: { domain: string } }
  | { kind: "unverified"; key: "auth.unverifiedUnknown"; params: Record<string, never> }
  | {
      kind: "via";
      key: "auth.via";
      params: { domain: string };
      tooltipKey: "auth.viaTooltip";
      tooltipParams: { from: string; via: string };
    }
  | { kind: "spoofed"; key: "auth.spoofed"; params: { shown: string; actual: string } };

/**
 * Resolves a backend `SenderState` to its display descriptor, or `null` when
 * nothing should be shown (unknown state, missing state, or Junk folder).
 */
export function labelFor(state: SenderState | null | undefined, inJunk = false): SenderBadgeView | null {
  if (inJunk || !state) return null;
  switch (state.kind) {
    case "verified":
      return { kind: "verified", key: "auth.verified", params: { domain: state.domain } };
    case "unverified":
      return state.fromDomain
        ? { kind: "unverified", key: "auth.unverified", params: { domain: state.fromDomain } }
        : { kind: "unverified", key: "auth.unverifiedUnknown", params: {} };
    case "via":
      return {
        kind: "via",
        key: "auth.via",
        params: { domain: state.viaDomain },
        tooltipKey: "auth.viaTooltip",
        tooltipParams: { from: state.fromDomain, via: state.viaDomain },
      };
    case "spoofed":
      return { kind: "spoofed", key: "auth.spoofed", params: { shown: state.shown, actual: state.actual } };
    case "unknown":
      return null;
  }
}

/**
 * Whether a message list row should show the discreet unverified-sender dot.
 * Only shown in the Inbox when the privacy setting is on and the state is
 * `unverified` or `spoofed` (never for `unknown`, `verified`, `via`, or Junk).
 */
export function showListAuthenticityMarker(
  state: SenderState | null | undefined,
  folderRole: string | null | undefined,
  settingEnabled: boolean,
): boolean {
  if (!settingEnabled || folderRole !== "inbox" || !state) return false;
  return state.kind === "unverified" || state.kind === "spoofed";
}
