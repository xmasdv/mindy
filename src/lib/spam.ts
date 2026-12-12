// Pure helpers for "Es spam" / "No es spam" and the Junk remote-image rule.
import { tp, tpFor } from "./i18n";

/** Which spam actions a set of source-folder roles offers. */
export function spamActions(roles: (string | null | undefined)[]): { spam: boolean; notSpam: boolean } {
  return {
    spam: roles.some((role) => role !== "junk"),
    notSpam: roles.some((role) => role === "junk"),
  };
}

/** Whether a message of this folder role may offer "show images" (never in Junk). */
export function canOfferImages(role: string | null | undefined): boolean {
  return role !== "junk";
}

export function spamToastMessage(spam: boolean, count: number): string {
  return tp(spam ? "spam.toast.reported" : "spam.toast.notSpam", count);
}

export function spamToastText(spam: boolean, count: number): { en: string; es: string } {
  const key = spam ? "spam.toast.reported" : "spam.toast.notSpam";
  return { en: tpFor("en", key, count), es: tpFor("es-419", key, count) };
}
