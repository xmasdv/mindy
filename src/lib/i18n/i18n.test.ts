import { describe, expect, it } from "vitest";
import { setLocale } from "#lib/locale.svelte";
import { LOCALES, t, tFor, tp, tpFor, type LocaleCode, type MessageKey, type PluralMessage } from "./index";

const PLACEHOLDER_RE = /\{(\w+)\}/g;

function placeholders(template: string): string[] {
  return [...new Set([...template.matchAll(PLACEHOLDER_RE)].map((m) => m[1]))].sort();
}

function allStrings(entry: string | PluralMessage): string[] {
  return typeof entry === "string" ? [entry] : Object.values(entry).filter((v): v is string => typeof v === "string");
}

describe("i18n catalogue parity", () => {
  const enKeys = Object.keys(LOCALES.en.messages).sort();
  const otherLocales = (Object.keys(LOCALES) as LocaleCode[]).filter((code) => code !== "en");

  it("every registered locale has the exact same keys and entry shapes as en", () => {
    expect(otherLocales.length).toBeGreaterThan(0);
    for (const code of otherLocales) {
      const messages = LOCALES[code].messages;
      expect(Object.keys(messages).sort(), `key mismatch in ${code}`).toEqual(enKeys);
      for (const key of enKeys) {
        const enEntry = LOCALES.en.messages[key as keyof typeof LOCALES.en.messages];
        const locEntry = messages[key as keyof typeof messages];
        expect(typeof locEntry, `shape mismatch for "${key}" in ${code}`).toBe(typeof enEntry);
        if (typeof enEntry !== "string") {
          expect(typeof (locEntry as PluralMessage).other, `missing "other" plural form for "${key}" in ${code}`).toBe("string");
        }
      }
    }
  });

  it("every registered locale matches en placeholders on every string and plural entry", () => {
    for (const code of otherLocales) {
      const messages = LOCALES[code].messages;
      for (const key of enKeys) {
        const enEntry = LOCALES.en.messages[key as keyof typeof LOCALES.en.messages];
        const locEntry = messages[key as keyof typeof messages];
        if (typeof enEntry === "string") {
          expect(placeholders(locEntry as string), `placeholders for "${key}" in ${code}`).toEqual(placeholders(enEntry));
          continue;
        }
        const enPlural = enEntry as PluralMessage;
        const locPlural = locEntry as PluralMessage;
        // `other` must match en.other placeholders verbatim.
        expect(placeholders(locPlural.other), `placeholders for "${key}.other" in ${code}`).toEqual(placeholders(enPlural.other));
        const allowed = new Set(allStrings(enPlural).flatMap(placeholders));
        const requiredNonCount = placeholders(enPlural.other).filter((p) => p !== "count");
        for (const [form, template] of Object.entries(locPlural)) {
          if (typeof template !== "string") continue;
          const used = placeholders(template);
          for (const name of used) {
            expect(allowed.has(name), `unexpected placeholder "{${name}}" in "${key}.${form}" (${code})`).toBe(true);
          }
          for (const req of requiredNonCount) {
            expect(used, `missing required placeholder "{${req}}" in "${key}.${form}" (${code})`).toContain(req);
          }
        }
      }
    }
  });

  it("es-419 catalogue uses tú register without voseo forms", () => {
    const voseo = /\b(vos|sos|tenés|podés|querés|hacés|elegí|revisá|agregá|ingresá|escribí|probá|guardá|confirmá|actualizá|cerrá|abrí|poné|borrá|usá|intentá|esperá|aguardá|seleccioná|configurá|mostrá|quitá)\b/i;
    const offenders: string[] = [];
    for (const [key, entry] of Object.entries(LOCALES["es-419"].messages)) {
      for (const text of allStrings(entry)) {
        const match = text.match(voseo);
        if (match) offenders.push(`${key}: "${match[0]}" in "${text}"`);
      }
    }
    expect(offenders).toEqual([]);
  });
});

describe("i18n formatting and Intl.PluralRules", () => {
  it("interpolates named parameters and leaves unknown placeholders intact", () => {
    expect(tFor("en", "mail.account.added", { email: "ada@example.com" })).toBe("Added ada@example.com");
    expect(tFor("es-419", "mail.account.added", { email: "ada@example.com" })).toBe("Se agregó ada@example.com");
    expect(tFor("en", "mail.account.added", {})).toBe("Added {email}");
    expect(tFor("en", "common.undo")).toBe("Undo");
  });

  it("selects plural categories via Intl.PluralRules for en and es-419 across 0, 1, 2, 5", () => {
    expect(tpFor("en", "drag.badge", 0)).toBe("Move 0 emails");
    expect(tpFor("en", "drag.badge", 1)).toBe("Move 1 email");
    expect(tpFor("en", "drag.badge", 2)).toBe("Move 2 emails");
    expect(tpFor("en", "drag.badge", 5)).toBe("Move 5 emails");

    expect(tpFor("es-419", "drag.badge", 0)).toBe("Mover 0 correos");
    expect(tpFor("es-419", "drag.badge", 1)).toBe("Mover 1 correo");
    expect(tpFor("es-419", "drag.badge", 2)).toBe("Mover 2 correos");
    expect(tpFor("es-419", "drag.badge", 5)).toBe("Mover 5 correos");

    expect(tpFor("en", "reader.trackers.blocked", 1)).toBe("Mindy blocked 1 tracker in this message.");
    expect(tpFor("en", "reader.trackers.blocked", 2)).toBe("Mindy blocked 2 trackers in this message.");
    expect(tpFor("en", "reader.trackers.stillBlocked", 1)).toBe("Showing images. 1 tracker stays blocked.");
    expect(tpFor("en", "reader.trackers.stillBlocked", 2)).toBe("Showing images. 2 trackers stay blocked.");

    expect(tpFor("es-419", "reader.trackers.blocked", 1)).toBe("Mindy bloqueó 1 rastreador en este mensaje.");
    expect(tpFor("es-419", "reader.trackers.blocked", 2)).toBe("Mindy bloqueó 2 rastreadores en este mensaje.");
    expect(tpFor("es-419", "reader.trackers.stillBlocked", 1)).toBe("Mostrando imágenes. 1 rastreador sigue bloqueado.");
    expect(tpFor("es-419", "reader.trackers.stillBlocked", 2)).toBe("Mostrando imágenes. 2 rastreadores siguen bloqueados.");
  });

  it("combines count and named parameters in pluralized messages", () => {
    expect(tpFor("en", "rules.applied.summary", 1, { moved: tpFor("en", "rules.applied.moved", 1) })).toBe("Rule applied to 1 existing message (1 moved).");
    expect(tpFor("en", "rules.applied.summary", 3, { moved: tpFor("en", "rules.applied.moved", 1) })).toBe("Rule applied to 3 existing messages (1 moved).");
    expect(tpFor("en", "rules.applied.summary", 3, { moved: tpFor("en", "rules.applied.moved", 2) })).toBe("Rule applied to 3 existing messages (2 moved).");
    expect(tpFor("es-419", "rules.applied.summary", 1, { moved: tpFor("es-419", "rules.applied.moved", 1) })).toBe("Regla aplicada a 1 mensaje existente (1 movido).");
    expect(tpFor("es-419", "rules.applied.summary", 3, { moved: tpFor("es-419", "rules.applied.moved", 1) })).toBe("Regla aplicada a 3 mensajes existentes (1 movido).");
    expect(tpFor("es-419", "rules.applied.summary", 3, { moved: tpFor("es-419", "rules.applied.moved", 2) })).toBe("Regla aplicada a 3 mensajes existentes (2 movidos).");
  });

  it("reads the active locale from locale.svelte", () => {
    setLocale("en");
    expect(t("common.undo" as MessageKey)).toBe("Undo");
    expect(tp("delete.toast.trashed", 1)).toBe("Moved to Trash");
    expect(tp("delete.toast.trashed", 4)).toBe("4 messages moved to Trash");

    setLocale("es-419");
    expect(t("common.undo")).toBe("Deshacer");
    expect(tp("delete.toast.trashed", 1)).toBe("Movido a la papelera");
    expect(tp("delete.toast.trashed", 4)).toBe("4 mensajes movidos a la papelera");
  });

  it("no production file defines or calls the removed tr() helper", () => {
    const sources = import.meta.glob(
      ["/src/lib/**/*.ts", "/src/lib/**/*.svelte", "/src/routes/**/*.ts", "/src/routes/**/*.svelte", "!/src/**/*.test.ts"],
      { query: "?raw", import: "default", eager: true },
    ) as Record<string, string>;
    expect(Object.keys(sources).length).toBeGreaterThan(20);
    const offenders: string[] = [];
    for (const [path, text] of Object.entries(sources)) {
      if (/\btr\s*\(/.test(text)) offenders.push(path);
    }
    expect(offenders).toEqual([]);
  });

  it("no user-facing string contains the technical term OAuth", () => {
    const offenders: string[] = [];
    for (const code of Object.keys(LOCALES) as LocaleCode[]) {
      for (const [key, entry] of Object.entries(LOCALES[code].messages)) {
        for (const text of allStrings(entry)) {
          if (/\boauth\b/i.test(text)) offenders.push(`${code}:${key}: "${text}"`);
        }
      }
    }
    expect(offenders).toEqual([]);
  });
});
