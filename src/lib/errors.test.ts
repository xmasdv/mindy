import { describe, expect, it } from "vitest";
import { INVALID_CODES, errorDetail, errorKind, errorRetryAfter, inSentence, userMessage, type AppErrorKind } from "./errors";
import { setLocale } from "./locale.svelte";
import { folderRef, refKey, sameFolder, sameRef, type MessageRef } from "./types";

const ref = (over: Partial<MessageRef> = {}): MessageRef => ({ accountId: "a", folder: "INBOX", uidValidity: 7, uid: 42, ...over });

describe("MessageRef helpers", () => {
  it("refKey is stable and distinguishes every field", () => {
    expect(refKey(ref())).toBe(refKey(ref()));
    for (const over of [{ accountId: "b" }, { folder: "Sent" }, { uidValidity: 8 }, { uid: 43 }]) {
      expect(refKey(ref(over))).not.toBe(refKey(ref()));
    }
  });
  it("refKey cannot collide through separators", () => {
    expect(refKey(ref({ accountId: "a|b", folder: "c" }))).not.toBe(refKey(ref({ accountId: "a", folder: "b|c" })));
  });
  it("sameRef compares identity and tolerates null", () => {
    expect(sameRef(ref(), ref())).toBe(true);
    expect(sameRef(ref(), ref({ uidValidity: 9 }))).toBe(false);
    expect(sameRef(ref(), null)).toBe(false);
    expect(sameRef(undefined, undefined)).toBe(false);
  });
  it("sameFolder ignores the uid but not the generation", () => {
    expect(sameFolder(ref(), ref({ uid: 1 }))).toBe(true);
    expect(sameFolder(ref(), ref({ uidValidity: 8 }))).toBe(false);
    expect(sameFolder(ref(), ref({ folder: "Sent" }))).toBe(false);
    expect(sameFolder(folderRef(ref()), ref())).toBe(true);
    expect(sameFolder(null, ref())).toBe(false);
  });
});

describe("typed errors", () => {
  it("parses the typed shape", () => {
    const e = { kind: "special_folder_missing", detail: "trash", message: "x" };
    expect(errorKind(e)).toBe("special_folder_missing");
    expect(errorDetail(e)).toBe("trash");
    expect(errorRetryAfter({ kind: "host_paused", retryAfter: 60 })).toBe(60);
  });
  it("unknown kinds and junk become unknown", () => {
    expect(errorKind({ kind: "weird" })).toBe("unknown");
    expect(errorKind(null)).toBe("unknown");
    expect(errorKind(42)).toBe("unknown");
  });
  it("falls back for plain strings and Errors", () => {
    expect(errorKind("confirm-permanent-delete")).toBe("confirm_permanent_delete");
    expect(errorKind(new Error("special-folder-missing:junk"))).toBe("special_folder_missing");
    expect(errorDetail("special-folder-missing:junk")).toBe("junk");
    expect(errorKind("The folder changed on the server; refresh")).toBe("stale_folder");
    expect(errorKind("boom")).toBe("unknown");
  });
  it("userMessage has English and Spanish text for every kind, never the raw message", () => {
    const kinds: AppErrorKind[] = ["stale_folder", "confirm_permanent_delete", "special_folder_missing", "timeout", "network", "auth", "invalid", "not_found", "blocked_attachment", "too_large", "refused", "host_paused", "host_unresponsive", "storage", "unknown"];
    for (const kind of kinds) {
      setLocale("en");
      const en = userMessage({ kind, detail: "trash", message: "RAW" });
      setLocale("es-419");
      const es = userMessage({ kind, detail: "trash", message: "RAW" });
      expect(en).not.toContain("RAW");
      expect(es).not.toBe(en);
    }
    setLocale("en");
    expect(userMessage({ kind: "special_folder_missing", detail: "trash" })).toContain("Trash");
    setLocale("es-419");
    expect(userMessage({ kind: "special_folder_missing", detail: "trash" })).toContain("Papelera");
    setLocale("en");
  });
});

describe("invalid input", () => {
  it("is worded by its detail code, in English and Spanish, and never by the backend's text", () => {
    setLocale("en");
    expect(userMessage({ kind: "invalid", detail: "rule_name", message: "RAW" })).toBe("Give the rule a name (up to 100 characters).");
    expect(userMessage({ kind: "invalid", detail: "special_folder_duplicate", message: "RAW" })).toContain("different folder");
    setLocale("es-419");
    expect(userMessage({ kind: "invalid", detail: "rule_name" })).toBe("Ponle un nombre a la regla (hasta 100 caracteres).");
    setLocale("en");
  });

  it("every code has its own text in both languages", () => {
    for (const detail of INVALID_CODES) {
      setLocale("en");
      const en = userMessage({ kind: "invalid", detail });
      setLocale("es-419");
      const es = userMessage({ kind: "invalid", detail });
      expect(en, detail).not.toBe("That request isn't valid.");
      expect(es, detail).not.toBe(en);
    }
    setLocale("en");
  });

  it("an unknown or inherited detail falls back to the generic message", () => {
    setLocale("en");
    for (const detail of [undefined, "nope", "constructor", "toString"]) {
      expect(userMessage({ kind: "invalid", detail })).toBe("That request isn't valid.");
    }
  });
});

describe("inSentence", () => {
  it("drops the final period so a sentence can continue", () => {
    expect(inSentence("Could not reach the server. Check your connection.")).toBe("Could not reach the server. Check your connection");
    expect(inSentence("No period")).toBe("No period");
    expect(inSentence("Ends with dots...  ")).toBe("Ends with dots");
  });
});
