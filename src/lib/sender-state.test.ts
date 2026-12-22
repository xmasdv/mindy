import { describe, expect, it } from "vitest";
import { labelFor, showListAuthenticityMarker } from "./sender-state";

describe("labelFor", () => {
  it("maps verified state to the verified i18n key and domain", () => {
    expect(labelFor({ kind: "verified", domain: "example.com" })).toEqual({
      kind: "verified",
      key: "auth.verified",
      params: { domain: "example.com" },
    });
  });

  it("maps unverified state with a From domain to auth.unverified", () => {
    expect(labelFor({ kind: "unverified", fromDomain: "bank.example" })).toEqual({
      kind: "unverified",
      key: "auth.unverified",
      params: { domain: "bank.example" },
    });
  });

  it("maps unverified state without a From domain to auth.unverifiedUnknown", () => {
    expect(labelFor({ kind: "unverified", fromDomain: null })).toEqual({
      kind: "unverified",
      key: "auth.unverifiedUnknown",
      params: {},
    });
  });

  it("maps via state to auth.via and tooltip params", () => {
    expect(labelFor({ kind: "via", fromDomain: "example.com", viaDomain: "sendgrid.net" })).toEqual({
      kind: "via",
      key: "auth.via",
      params: { domain: "sendgrid.net" },
      tooltipKey: "auth.viaTooltip",
      tooltipParams: { from: "example.com", via: "sendgrid.net" },
    });
  });

  it("maps spoofed state to auth.spoofed with shown and actual addresses", () => {
    expect(labelFor({ kind: "spoofed", shown: "bank@bank.com", actual: "evil@x.com" })).toEqual({
      kind: "spoofed",
      key: "auth.spoofed",
      params: { shown: "bank@bank.com", actual: "evil@x.com" },
    });
  });

  it("returns null for unknown, missing, or Junk messages", () => {
    expect(labelFor({ kind: "unknown" })).toBeNull();
    expect(labelFor(null)).toBeNull();
    expect(labelFor(undefined)).toBeNull();
    expect(labelFor({ kind: "verified", domain: "example.com" }, true)).toBeNull();
    expect(labelFor({ kind: "unverified", fromDomain: "example.com" }, true)).toBeNull();
    expect(labelFor({ kind: "spoofed", shown: "a@b.com", actual: "c@d.com" }, true)).toBeNull();
  });
});

describe("showListAuthenticityMarker", () => {
  it("shows only for unverified and spoofed messages in the Inbox when enabled", () => {
    expect(showListAuthenticityMarker({ kind: "unverified", fromDomain: "example.com" }, "inbox", true)).toBe(true);
    expect(showListAuthenticityMarker({ kind: "unverified", fromDomain: null }, "inbox", true)).toBe(true);
    expect(showListAuthenticityMarker({ kind: "spoofed", shown: "bank@bank.com", actual: "evil@x.com" }, "inbox", true)).toBe(true);
  });

  it("never shows for verified, via, unknown, or missing states", () => {
    expect(showListAuthenticityMarker({ kind: "verified", domain: "example.com" }, "inbox", true)).toBe(false);
    expect(showListAuthenticityMarker({ kind: "via", fromDomain: "example.com", viaDomain: "sendgrid.net" }, "inbox", true)).toBe(false);
    expect(showListAuthenticityMarker({ kind: "unknown" }, "inbox", true)).toBe(false);
    expect(showListAuthenticityMarker(undefined, "inbox", true)).toBe(false);
  });

  it("never shows outside Inbox or when the setting is off", () => {
    const unverified = { kind: "unverified", fromDomain: "example.com" } as const;
    const spoofed = { kind: "spoofed", shown: "bank@bank.com", actual: "evil@x.com" } as const;
    for (const role of ["junk", "sent", "drafts", "trash", "archive", null, undefined]) {
      expect(showListAuthenticityMarker(unverified, role, true)).toBe(false);
      expect(showListAuthenticityMarker(spoofed, role, true)).toBe(false);
    }
    expect(showListAuthenticityMarker(unverified, "inbox", false)).toBe(false);
    expect(showListAuthenticityMarker(spoofed, "inbox", false)).toBe(false);
  });
});
