// The contacts window hands an action to the main window: "write to" or "search the mail of" an address.
// Desktop: a Tauri event (the contacts capability may emit it). Browser preview: a BroadcastChannel
// between the two tabs. Nothing is stored; a missing listener simply drops the action.
import { emit, listen } from "@tauri-apps/api/event";
import { isTauri } from "../api";
import type { Address } from "../types";

export const CONTACTS_ACTION_EVENT = "contacts:action";
const CHANNEL = "mindy-contacts";

/**
 * Actions between the two windows. The main window sends "show" (select a person) and "search" (fill the
 * search); the contacts window sends "write" and "searchMail" to the main window.
 */
export type ContactsAction =
  | { kind: "write" | "searchMail" | "show"; address: Address }
  | { kind: "search"; query: string };

function isAction(value: unknown): value is ContactsAction {
  if (!value || typeof value !== "object") return false;
  const v = value as Partial<ContactsAction> & { query?: unknown };
  if (v.kind === "search") return typeof v.query === "string";
  if (v.kind !== "write" && v.kind !== "searchMail" && v.kind !== "show") return false;
  const address = (v as { address?: Partial<Address> }).address;
  return !!address && typeof address.email === "string";
}

/** Sends an action to the other window (the events reach every window; each one ignores the kinds it does not handle). */
export function sendContactsAction(action: ContactsAction): void {
  if (isTauri) {
    void emit(CONTACTS_ACTION_EVENT, action);
  } else if (typeof BroadcastChannel !== "undefined") {
    const channel = new BroadcastChannel(CHANNEL);
    channel.postMessage(action);
    channel.close();
  }
}

/** Calls `handler` for each valid action sent by the contacts window. Returns a function that stops listening. */
export function onContactsAction(handler: (action: ContactsAction) => void): () => void {
  if (isTauri) {
    let off: (() => void) | undefined;
    let stopped = false;
    void listen<unknown>(CONTACTS_ACTION_EVENT, (event) => {
      if (isAction(event.payload)) handler(event.payload);
    }).then((unlisten) => {
      if (stopped) unlisten();
      else off = unlisten;
    });
    return () => {
      stopped = true;
      off?.();
    };
  }
  if (typeof BroadcastChannel === "undefined") return () => {};
  const channel = new BroadcastChannel(CHANNEL);
  channel.onmessage = (event: MessageEvent<unknown>) => {
    if (isAction(event.data)) handler(event.data);
  };
  return () => channel.close();
}
