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
