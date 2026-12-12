import type { Security, ServerConfig } from "./types";

export interface DiscoveredSettings {
  source: "builtin" | "autoconfig" | "guess";
  imap: ServerConfig;
  smtp: ServerConfig;
  username: string;
}

export type DiscoverField = "username" | "imapHost" | "imapPort" | "imapSecurity" | "smtpHost" | "smtpPort" | "smtpSecurity";

export interface DiscoverFormValues {
  username: string;
  imapHost: string;
  imapPort: number;
  imapSecurity: Security;
  smtpHost: string;
  smtpPort: number;
  smtpSecurity: Security;
}

/** Values detection wants to fill, leaving out every field the user edited by hand. */
export function discoveryPatch(found: DiscoveredSettings, edited: ReadonlySet<DiscoverField>): Partial<DiscoverFormValues> {
  const all: DiscoverFormValues = {
    username: found.username,
    imapHost: found.imap.host,
    imapPort: found.imap.port,
    imapSecurity: found.imap.security,
    smtpHost: found.smtp.host,
    smtpPort: found.smtp.port,
    smtpSecurity: found.smtp.security,
  };
  const patch: Partial<DiscoverFormValues> = {};
  for (const key of Object.keys(all) as DiscoverField[]) {
    if (!edited.has(key)) (patch as Record<string, unknown>)[key] = all[key];
  }
  return patch;
}

export function emailDomain(email: string): string {
  return email.split("@").pop()?.trim().toLowerCase() ?? "";
}

/**
 * Microsoft personal mail (Outlook.com, Hotmail, Live, MSN and their country
 * domains). Microsoft accepts only its own sign-in for these, never a password.
 */
export function isMicrosoftPersonalDomain(domain: string): boolean {
  return /^(outlook|hotmail|live|msn)\.(com|[a-z]{2}|com?\.[a-z]{2})$/.test(domain.trim().toLowerCase());
}

/** What each field holds before anything is detected. */
export const FIELD_DEFAULTS: DiscoverFormValues = {
  username: "",
  imapHost: "",
  imapPort: 993,
  imapSecurity: "tls",
  smtpHost: "",
  smtpPort: 465,
  smtpSecurity: "tls",
};

/**
 * When the email changes, values that detection filled (and the user did not
 * touch) go back to their defaults so they can never be paired with the new
 * address. Fields edited by hand are kept.
 */
export function clearAutoFilled(auto: ReadonlySet<DiscoverField>, edited: ReadonlySet<DiscoverField>): Partial<DiscoverFormValues> {
  const patch: Partial<DiscoverFormValues> = {};
  for (const key of auto) {
    if (!edited.has(key)) (patch as Record<string, unknown>)[key] = FIELD_DEFAULTS[key];
  }
  return patch;
}

/** Fields a patch fills, to remember them as detection-supplied. */
export function patchFields(patch: Partial<DiscoverFormValues>): DiscoverField[] {
  return (Object.keys(patch) as DiscoverField[]).filter((k) => patch[k] !== undefined);
}

export type LookupState = "idle" | "pending" | "detecting" | "found" | "failed";

/** Submitting is blocked while a lookup for the current address is outstanding. */
export function lookupBlocksSubmit(state: LookupState): boolean {
  return state === "pending" || state === "detecting";
}

export const SERVER_FIELDS: DiscoverField[] = ["imapHost", "imapPort", "imapSecurity", "smtpHost", "smtpPort", "smtpSecurity"];

/** What a provider preset fills: server fields the user has not edited, never the username. */
export function presetPatch(servers: Pick<DiscoveredSettings, "imap" | "smtp">, edited: ReadonlySet<DiscoverField>): Partial<DiscoverFormValues> {
  return discoveryPatch({ source: "builtin", username: "", ...servers }, new Set<DiscoverField>([...edited, "username"]));
}

/** True when hand-edited server fields kept a preset from filling everything. */
export function presetKeptEdits(edited: ReadonlySet<DiscoverField>): boolean {
  return SERVER_FIELDS.some((f) => edited.has(f));
}
