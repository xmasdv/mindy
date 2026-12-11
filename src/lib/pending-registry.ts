// Drafts claimed by a send waiting out its undo window (or being delivered), so the same draft cannot be
// opened or sent a second time. A claim is made synchronously when the send starts and released when it ends.
import { refKey, type DraftRef } from "./types";

const claims = new Map<string, string | null>();
let counter = 0;

export const SEND_PENDING_EN = "This message is being sent.";
export const SEND_PENDING_ES = "Este mensaje se está enviando.";

/**
 * Claims a send (and the draft it will remove, if any); `release` ends the claim. An atomic check-and-set:
 * null when another send already holds this draft.
 */
export function claimSend(draft: DraftRef | null): { id: string; release(): void } | null {
  if (draft && isSendPending(draft)) return null;
  const id = `send-${++counter}`;
  claims.set(id, draft ? refKey(draft) : null);
  return { id, release: () => void claims.delete(id) };
}

/** Whether this draft is claimed by a send right now. */
export function isSendPending(draft: DraftRef): boolean {
  const key = refKey(draft);
  return [...claims.values()].some((claimed) => claimed === key);
}
