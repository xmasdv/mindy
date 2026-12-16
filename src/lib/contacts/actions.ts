// The actions of a person's card, in the order the owner asked for, and only the ones that apply.
// Pure: the card turns each entry into a button, a menu or a link. Links are built here so the tests pin them.
import type { Contact } from "../ipc-types.generated";
import type { Address } from "../types";
import { normalizePhone, telUrl, whatsappUrl } from "./phone";

export const TEAMS_CHAT = "https://teams.microsoft.com/l/chat/0/0?users=";
export const TEAMS_CALL = "https://teams.microsoft.com/l/call/0/0?users=";
export const MEET_NEW = "https://meet.google.com/new";

/** One phone of the person: how it was typed, its tel: link and its WhatsApp link (null when it is not a number). */
export interface PhoneEntry {
  label: string;
  typed: string;
  tel: string | null;
  whatsapp: string | null;
}

export type CardAction =
  | { kind: "write" }
  | { kind: "call"; phones: PhoneEntry[] }
  | { kind: "teams"; chat: string; call: string }
  | { kind: "meet"; href: string }
  | { kind: "whatsapp"; phones: PhoneEntry[] }
  | { kind: "searchMail" }
  | { kind: "add" };

/** The phones of a contact, normalised with the default country. A phone that is not a number keeps no links. */
export function phoneEntries(contact: Contact | null, country: string): PhoneEntry[] {
  return (contact?.phones ?? []).map((phone) => {
    const e164 = normalizePhone(phone.value, country);
    return {
      label: phone.label,
      typed: phone.value,
      tel: e164 ? telUrl(e164) : null,
      whatsapp: e164 ? whatsappUrl(e164) : null,
    };
  });
}

/** Teams deep links name the person by address. */
export function teamsLinks(email: string): { chat: string; call: string } {
  const who = encodeURIComponent(email);
  return { chat: `${TEAMS_CHAT}${who}`, call: `${TEAMS_CALL}${who}` };
}

export interface CardInput {
  /** The person's address (the primary one, or the sender's). Null when there is none. */
  address: Address | null;
  /** The contact that has the address, if the book has one. */
  contact: Contact | null;
  /** The default country for phone numbers (Settings). */
  country: string;
}

/**
 * The card's actions in order: write, call, Teams, Meet, WhatsApp, search mail, add to contacts.
 * Call and WhatsApp show only when there is a phone (WhatsApp only for a phone that is a number);
 * Teams, Meet and search need an address; "add" shows only for a person who is not in the book.
 */
export function cardActions(input: CardInput): CardAction[] {
  const { address, contact, country } = input;
  const actions: CardAction[] = [];
  if (address) actions.push({ kind: "write" });
  const phones = phoneEntries(contact, country);
  if (phones.some((p) => p.tel)) actions.push({ kind: "call", phones: phones.filter((p) => p.tel) });
  if (address) {
    const teams = teamsLinks(address.email);
    actions.push({ kind: "teams", chat: teams.chat, call: teams.call });
    actions.push({ kind: "meet", href: MEET_NEW });
  }
  if (phones.some((p) => p.whatsapp)) actions.push({ kind: "whatsapp", phones: phones.filter((p) => p.whatsapp) });
  if (address) actions.push({ kind: "searchMail" });
  if (address && !contact) actions.push({ kind: "add" });
  return actions;
}
