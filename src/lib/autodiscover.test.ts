import { describe, expect, it } from "vitest";
import { FIELD_DEFAULTS, presetKeptEdits, presetPatch, clearAutoFilled, discoveryPatch, emailDomain, isMicrosoftPersonalDomain, lookupBlocksSubmit, patchFields, type DiscoverField, type DiscoverFormValues, type DiscoveredSettings, type LookupState } from "./autodiscover";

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

describe("changing the address after a detection", () => {
  const B = (): DiscoveredSettings => ({ ...found, source: "guess" });

  function simulate() {
    const form: DiscoverFormValues = { ...FIELD_DEFAULTS };
    const edited = new Set<DiscoverField>();
    const auto = new Set<DiscoverField>();
    let state: LookupState = "idle";
    const fill = (f: DiscoveredSettings) => {
      const patch = discoveryPatch(f, edited);
      Object.assign(form, patch);
      for (const k of patchFields(patch)) auto.add(k);
      state = "found";
    };
    const emailChanged = () => {
      Object.assign(form, clearAutoFilled(auto, edited));
      auto.clear();
      state = "idle";
    };
    const type = (k: DiscoverField, v: string | number) => {
      (form as unknown as Record<string, unknown>)[k] = v;
      edited.add(k);
      auto.delete(k);
    };
    return { form, edited, fill, emailChanged, type, setState: (s: LookupState) => (state = s), get state() { return state; } };
  }

  it("clears A's fields and blocks submit while B is pending", () => {
    const s = simulate();
    s.fill(found);
    expect(s.form.imapHost).toBe("imap.example.org");
    s.emailChanged();
    s.setState("pending");
    expect(s.form).toEqual(FIELD_DEFAULTS);
    expect(lookupBlocksSubmit(s.state)).toBe(true);
    s.setState("detecting");
    expect(lookupBlocksSubmit(s.state)).toBe(true);
  });

  it("leaves fields empty after B fails and unblocks submit", () => {
    const s = simulate();
    s.fill(found);
    s.emailChanged();
    s.setState("failed");
    expect(s.form.imapHost).toBe("");
    expect(s.form.smtpHost).toBe("");
    expect(lookupBlocksSubmit(s.state)).toBe(false);
  });

  it("keeps manual edits through the change and a later detection", () => {
    const s = simulate();
    s.fill(found);
    s.type("smtpHost", "smtp.mine.org");
    s.emailChanged();
    expect(s.form.smtpHost).toBe("smtp.mine.org");
    expect(s.form.imapHost).toBe("");
    s.fill(B());
    expect(s.form.smtpHost).toBe("smtp.mine.org");
    expect(s.form.imapHost).toBe("imap.example.org");
  });

  it("lookupBlocksSubmit is false when idle, found or failed", () => {
    for (const st of ["idle", "found", "failed"] as const) expect(lookupBlocksSubmit(st)).toBe(false);
  });
});

describe("provider preset", () => {
  const preset = { imap: { host: "imap.gmail.com", port: 993, security: "tls" as const }, smtp: { host: "smtp.gmail.com", port: 465, security: "tls" as const } };

  it("keeps a hand-edited IMAP host and fills the rest, never the username", () => {
    const edited = new Set<DiscoverField>(["imapHost"]);
    const patch = presetPatch(preset, edited);
    expect(patch).not.toHaveProperty("imapHost");
    expect(patch).not.toHaveProperty("username");
    expect(patch.smtpHost).toBe("smtp.gmail.com");
    expect(presetKeptEdits(edited)).toBe(true);
    expect(presetKeptEdits(new Set())).toBe(false);
    expect(presetKeptEdits(new Set<DiscoverField>(["username"]))).toBe(false);
  });

  it("leaves an untouched username auto so an email change clears it", () => {
    const auto = new Set<DiscoverField>(["username"]);
    const edited = new Set<DiscoverField>(["imapHost"]);
    for (const f of patchFields(presetPatch(preset, edited))) auto.add(f);
    expect(edited.has("username")).toBe(false);
    expect(clearAutoFilled(auto, edited).username).toBe("");
    expect(clearAutoFilled(auto, edited)).not.toHaveProperty("imapHost");
  });

  it("explicit replace overwrites edited server fields", () => {
    const patch = presetPatch(preset, new Set());
    expect(patch.imapHost).toBe("imap.gmail.com");
    expect(patch.smtpPort).toBe(465);
  });
});

describe("isMicrosoftPersonalDomain", () => {
  it.each(["outlook.com", "hotmail.com", "live.com", "msn.com", "hotmail.es", "hotmail.com.ar", "outlook.es", "live.com.mx", "hotmail.co.uk", "OUTLOOK.COM"])("%s is a Microsoft personal account", (domain) => {
    expect(isMicrosoftPersonalDomain(domain)).toBe(true);
  });
  it.each(["gmail.com", "example.com", "myhotmail.com", "outlook.example.com", "live.example", "company.onmicrosoft.com", ""])("%s is not", (domain) => {
    expect(isMicrosoftPersonalDomain(domain)).toBe(false);
  });
});
