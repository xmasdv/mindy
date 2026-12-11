// Pure helpers for "Es spam" / "No es spam" and the Junk remote-image rule.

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

export function spamToastText(spam: boolean, count: number): { en: string; es: string } {
  if (spam) {
    return count === 1
      ? { en: "Reported as spam and moved to Junk", es: "Marcado como spam y movido a no deseado" }
      : { en: `${count} messages reported as spam and moved to Junk`, es: `${count} mensajes marcados como spam y movidos a no deseado` };
  }
  return count === 1
    ? { en: "Marked as not spam and moved to the Inbox", es: "Marcado como no spam y movido a la bandeja de entrada" }
    : { en: `${count} messages marked as not spam and moved to the Inbox`, es: `${count} mensajes marcados como no spam y movidos a la bandeja de entrada` };
}
