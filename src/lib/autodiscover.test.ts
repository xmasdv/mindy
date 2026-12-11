import { describe, expect, it } from "vitest";
import { discoveryPatch, emailDomain, type DiscoverField, type DiscoveredSettings } from "./autodiscover";

const found: DiscoveredSettings = {
  source: "autoconfig",
  username: "ada@example.org",
  imap: { host: "imap.example.org", port: 993, security: "tls" },
  smtp: { host: "smtp.example.org", port: 587, security: "starttls" },
};

describe("discoveryPatch", () => {
  it("fills every field when nothing was edited", () => {
    expect(discoveryPatch(found, new Set())).toEqual({
      username: "ada@example.org",
      imapHost: "imap.example.org",
      imapPort: 993,
      imapSecurity: "tls",
      smtpHost: "smtp.example.org",
      smtpPort: 587,
      smtpSecurity: "starttls",
    });
  });

  it("never overwrites fields edited by hand", () => {
    const edited = new Set<DiscoverField>(["imapHost", "smtpPort", "username"]);
    const patch = discoveryPatch(found, edited);
    expect(patch).not.toHaveProperty("imapHost");
    expect(patch).not.toHaveProperty("smtpPort");
    expect(patch).not.toHaveProperty("username");
    expect(patch.smtpHost).toBe("smtp.example.org");
    expect(patch.imapPort).toBe(993);
  });

  it("returns nothing when everything was edited", () => {
    const all = new Set<DiscoverField>(["username", "imapHost", "imapPort", "imapSecurity", "smtpHost", "smtpPort", "smtpSecurity"]);
    expect(discoveryPatch(found, all)).toEqual({});
  });
});

describe("emailDomain", () => {
  it("lowercases and trims the domain", () => {
    expect(emailDomain(" Ada@Example.ORG ")).toBe("example.org");
  });
});
