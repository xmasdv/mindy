// Sends waiting out their undo window, keyed by client id and by the drafts they carry, so a draft
// that is being sent cannot be opened or sent a second time.
import { refKey, type DraftRef } from "./types";

const inFlight = new Map<string, Set<string>>();
let counter = 0;

export const SEND_PENDING_EN = "This message is being sent.";
export const SEND_PENDING_ES = "Este mensaje se está enviando.";

/** Registers a send; the returned keys set is where its drafts are added. */
export function registerSend(): { id: string; keys: Set<string>; done(): void } {
  const id = `send-${++counter}`;
  const keys = new Set<string>();
  inFlight.set(id, keys);
  return { id, keys, done: () => void inFlight.delete(id) };
}

/** Whether this draft is being sent right now. */
export function isSendPending(draft: DraftRef): boolean {
  const key = refKey(draft);
  return [...inFlight.values()].some((keys) => keys.has(key));
}
