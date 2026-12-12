// Keyed i18n lookup and Intl.PluralRules formatting.
// Adding a locale = adding `src/lib/i18n/<lang>.ts` (satisfying `Catalogue`) + 1 entry in `LOCALES`.
import { currentLocale } from "#lib/locale.svelte";
import { en, type AnyMessageKey, type Catalogue, type MessageKey, type PluralKey, type PluralMessage } from "./en";
import { es } from "./es";

export type { AnyMessageKey, Catalogue, MessageKey, PluralKey, PluralMessage };

export interface LocaleDefinition {
  readonly tag: string;
  readonly messages: Catalogue;
}

export const LOCALES = {
  en: { tag: "en", messages: en },
  "es-419": { tag: "es-419", messages: es },
} as const satisfies Record<string, LocaleDefinition>;

export type LocaleCode = keyof typeof LOCALES;
export type Params = Record<string, string | number>;

const pluralRules = new Map<string, Intl.PluralRules>();

function rulesFor(tag: string): Intl.PluralRules {
  let rules = pluralRules.get(tag);
  if (!rules) {
    rules = new Intl.PluralRules(tag);
    pluralRules.set(tag, rules);
  }
  return rules;
}

function interpolate(template: string, params?: Params): string {
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (match, name: string) =>
    Object.hasOwn(params, name) ? String(params[name]) : match,
  );
}

function resolveLocale(code: string): LocaleDefinition {
  return Object.hasOwn(LOCALES, code) ? LOCALES[code as LocaleCode] : LOCALES.en;
}

/** Translates a plain message key for an explicit locale code. */
export function tFor(locale: LocaleCode, key: MessageKey, params?: Params): string {
  const entry = resolveLocale(locale).messages[key];
  return interpolate(entry, params);
}

/** Translates a pluralized message key for an explicit locale code using Intl.PluralRules. */
export function tpFor(locale: LocaleCode, key: PluralKey, count: number, params?: Params): string {
  const def = resolveLocale(locale);
  const entry: PluralMessage = def.messages[key];
  const category = rulesFor(def.tag).select(count);
  const template = entry[category] ?? entry.other;
  return interpolate(template, { count, ...params });
}

/** Translates a plain message key for the active UI locale (reactive in Svelte 5). */
export function t(key: MessageKey, params?: Params): string {
  return tFor(currentLocale(), key, params);
}

/** Translates a pluralized message key for the active UI locale using Intl.PluralRules (reactive in Svelte 5). */
export function tp(key: PluralKey, count: number, params?: Params): string {
  return tpFor(currentLocale(), key, count, params);
}
