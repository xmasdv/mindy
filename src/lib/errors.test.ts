import { describe, expect, it } from "vitest";
import { AUTH_MESSAGES, INVALID_CODES, errorDetail, errorKind, errorReason, errorRetryAfter, imageFailureMessage, inSentence, userMessage, type AppErrorKind } from "./errors";
import { setLocale } from "./locale.svelte";
import { folderRef, refKey, sameFolder, sameRef, type MessageRef } from "./types";

const rustErrors = import.meta.glob("../../src-tauri/src/error.rs", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

describe("sign-in errors", () => {
  it("words every sign-in code of the backend and nothing else", () => {
    const module = /pub mod sign_in \{([\s\S]*?)\n\}/.exec(Object.values(rustErrors)[0] ?? "")?.[1] ?? "";
    const codes = [...module.matchAll(/pub const \w+: &str = "(\w+)";/g)].map((m) => m[1]).sort();
    expect(codes.length).toBeGreaterThan(0);
    expect(Object.keys(AUTH_MESSAGES).sort()).toEqual(codes);
  });

  it("words Microsoft work-account auth errors in English and Spanish with IT admin guidance", () => {
    for (const detail of ["admin_consent", "conditional_access", "auth_disabled"]) {
      setLocale("en");
      const en = userMessage({ kind: "auth", detail });
      setLocale("es-419");
      const es = userMessage({ kind: "auth", detail });
      expect(en, detail).not.toBe("Sign-in failed. Check your credentials.");
      expect(es, detail).not.toBe("No se pudo iniciar sesión. Revisa tus credenciales.");
      expect(es, detail).not.toBe(en);
    }
    setLocale("en");
  });

  it("keeps shared sign-in expiry and denial messages provider-neutral across locales", () => {
    for (const locale of ["en", "es-419"] as const) {
      setLocale(locale);
      for (const detail of ["expired", "access_denied", "cancelled"]) {
        expect(userMessage({ kind: "auth", detail }), `${locale}:${detail}`).not.toMatch(/google|gmail/i);
      }
    }
    setLocale("en");
  });
});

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
  it("never parses text: a plain string or an Error without a kind is unknown", () => {
    for (const text of ["confirm-permanent-delete", "special-folder-missing:junk", "The folder changed on the server; refresh", "boom"]) {
      expect(errorKind(text)).toBe("unknown");
      expect(errorKind(new Error(text))).toBe("unknown");
      expect(errorDetail(text)).toBeUndefined();
    }
  });
  it("carries a typed reason as data", () => {
    expect(errorReason({ kind: "network", detail: "reset", message: "RAW" })).toEqual({ kind: "network", detail: "reset" });
    expect(errorReason({ kind: "timeout" })).toEqual({ kind: "timeout" });
    expect(errorReason("boom")).toEqual({ kind: "unknown" });
    setLocale("es-419");
    expect(userMessage({ kind: "network", detail: "reset" })).toBe("Se interrumpió la conexión con el servidor. Inténtalo de nuevo.");
    expect(userMessage({ kind: "refused", detail: "needs_uidplus" })).toContain("UIDPLUS");
    expect(userMessage({ kind: "refused", detail: "server_busy" })).toContain("ocupado");
    expect(userMessage({ kind: "blocked_attachment", detail: "antivirus" })).toBe("Tu antivirus bloqueó este archivo.");
    expect(userMessage({ kind: "unknown", detail: "not_attempted" })).toBe("No se intentó porque un paso anterior se detuvo.");
    setLocale("en");
    expect(userMessage({ kind: "refused", detail: "server_busy" })).toContain("busy");
    expect(userMessage({ kind: "update_failed", detail: "install" })).toBe("The update could not be installed.");
  });
  it("words every signature image failure, with the http:// note", () => {
    for (const kind of ["not_supported", "content_mismatch", "unreadable", "dimensions", "optimize_failed", "malformed", "timeout", "network", "refused", "too_large", "size_limit", "tag_too_large", "too_many_images"] as const) {
      setLocale("en");
      const en = imageFailureMessage({ url: "https://x.test/a.png", kind });
      setLocale("es-419");
      expect(imageFailureMessage({ url: "https://x.test/a.png", kind })).not.toBe(en);
    }
    setLocale("en");
    expect(imageFailureMessage({ url: "https://x.test/a.png", kind: "not_supported", detail: "image/tiff" })).toContain("image/tiff");
    expect(imageFailureMessage({ url: "http://x.test/a.png", kind: "timeout" })).toContain("removed when the signature is saved");
  });
  it("userMessage has English and Spanish text for every kind, never the raw message", () => {
    const kinds: AppErrorKind[] = ["stale_folder", "confirm_permanent_delete", "special_folder_missing", "timeout", "network", "auth", "invalid", "not_found", "blocked_attachment", "too_large", "refused", "host_paused", "host_unresponsive", "storage", "update_failed", "unknown"];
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
    expect(userMessage({ kind: "host_paused", detail: "mail.example.com" })).toBe("Reconnecting to mail.example.com shortly.");
    setLocale("es-419");
    expect(userMessage({ kind: "special_folder_missing", detail: "trash" })).toContain("Papelera");
    expect(userMessage({ kind: "host_paused", detail: "mail.example.com" })).toBe("Reconectando con mail.example.com en breve.");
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
