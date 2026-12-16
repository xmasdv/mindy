// What happens after a send the server accepted (never on undo or failure): the addresses are counted for
// suggestions, and a reply may offer to add the people it went to who are not in the book yet.
// Best effort: a failure here is not a failed send, so nothing in this file throws to the caller.
import { api } from "../api";
import { t, tp } from "../i18n";
import { toasts } from "../toast.svelte";
import { contacts } from "../stores/contacts.svelte";
import { addOffer } from "./add-offer.svelte";
import { addressOf, sentAddresses, unknownRecipients } from "./add-on-reply";

export interface AcceptedRecipients {
  to: readonly string[];
  cc: readonly string[];
  bcc: readonly string[];
  /** True for a reply or reply-all: only those offer to add contacts. */
  reply: boolean;
  /** The sending account's own address: a reply-all can copy it back, and it is never offered. */
  own?: readonly string[];
}

export async function afterAcceptedSend(sent: AcceptedRecipients): Promise<void> {
  try {
    const addresses = sentAddresses(sent.to, sent.cc, sent.bcc);
    if (addresses.length) {
      // The backend keeps the counts only while counting is on; the book is read again so the ranking sees them.
      await api.recordSent(addresses);
      await contacts.load();
    }
    if (sent.reply) await offerNewContacts([...sent.to, ...sent.cc], sent.own ?? []);
  } catch {
    // Counting and the offer are optional: the message was sent, and that is all the user needs to know.
  }
}

async function offerNewContacts(entries: readonly string[], own: readonly string[]): Promise<void> {
  await contacts.loadSettings();
  if (!contacts.settings.addOnReply) return;
  await contacts.ensureLoaded();
  const mine = new Set(own.map((email) => email.trim().toLowerCase()));
  const unknown = unknownRecipients(entries.map(addressOf), (email) => {
    const key = email.trim().toLowerCase();
    return mine.has(key) || contacts.byEmail.has(key);
  });
  if (unknown.length === 0) return;
  const label = t("contacts.addOnReply.action");
  if (unknown.length === 1) {
    const [only] = unknown;
    toasts.offer(t("contacts.addOnReply.one", { name: only.name ?? only.email }), {
      label,
      run: () => contacts.openEditor(null, only),
    });
    return;
  }
  toasts.offer(tp("contacts.addOnReply.many", unknown.length, { count: unknown.length }), {
    label,
    run: () => addOffer.open(unknown),
  });
}
