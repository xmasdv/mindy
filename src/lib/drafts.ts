// Server drafts: debounced autosave and resuming a draft in the composer.
// Nothing is stored locally; the IMAP Drafts folder is the only copy.
import { extractEmail, formatAddressList, invalidRecipients, isValidEmail, parseAddressList, type ComposeDraft } from "./format";
import { refOf, type DraftDetail, type DraftRef } from "./types";

export const AUTOSAVE_DELAY_MS = 4000;

/**
 * Debounced, serialized autosave. At most one save runs at a time, a failed
 * save is never retried by itself (the next edit schedules a new one), and
 * `flush()`/`settle()` let close and send wait for the draft to be on the server.
 */
export function createAutosave(save: () => Promise<void>, delayMs: number, onError: (error: unknown) => void) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let dirty = false;
  let stopped = false;
  let running: Promise<void> | null = null;
  let failed = false;

  async function drain() {
    if (!dirty || stopped) return;
    dirty = false;
    failed = false;
    try {
      await save();
    } catch (error) {
      failed = true;
      try {
        onError(error);
      } catch {
        // An error listener must never make settle() reject.
      }
    }
    // Edits made during the save get their own, later save.
    if (dirty && !stopped) {
      clearTimeout(timer);
      timer = setTimeout(() => void run(), delayMs);
    }
  }

  function run(): Promise<void> {
    running ??= drain().finally(() => { running = null; });
    return running;
  }

  return {
    /** An edit happened: save once the user pauses. */
    touch() {
      if (stopped) return;
      dirty = true;
      clearTimeout(timer);
      timer = setTimeout(() => void run(), delayMs);
    },
    /** Saves pending edits now and waits until nothing is in flight. */
    async flush() {
      clearTimeout(timer);
      if (dirty && !stopped) await run();
      else if (running) await running;
    },
    /** Waits for an in-flight save without starting a new one. */
    async settle() {
      if (running) await running;
    },
    /** No further saves; used before discarding or after sending. */
    stop() {
      stopped = true;
      dirty = false;
      clearTimeout(timer);
    },
    /** Allows saves again after `stop()` (a failed discard, an undone send). */
    start() {
      stopped = false;
    },
    /** Whether the most recent save attempt failed. */
    get failed() {
      return failed;
    },
    get pending() {
      return dirty || running !== null;
    },
  };
}

/** Only addresses that parse are sent to the server draft; the field keeps the rest while typing. */
export function validRecipients(input: string): string[] {
  const bad = new Set(invalidRecipients(input));
  return parseAddressList(input).filter((entry) => !bad.has(entry) && isValidEmail(extractEmail(entry)));
}

/** Builds the composer state for a draft opened from the Drafts folder. */
export function resumedDraft(accountId: string, detail: DraftDetail): ComposeDraft {
  const message = detail.message;
  return {
    mode: "new",
    accountId,
    to: formatAddressList(message.to),
    cc: formatAddressList(message.cc),
    bcc: formatAddressList(detail.bcc),
    subject: message.subject,
    quote: "",
    inReplyTo: detail.inReplyTo,
    references: [...message.references],
    // Attachments stay on the server: they are re-read from the draft itself,
    // the same way a forwarded message's attachments are.
    forward: message.attachments.length
      ? {
          ref: refOf(message),
          attachments: message.attachments.map((a) => ({ index: a.index, filename: a.filename, size: a.size })),
        }
      : null,
    resume: { draft: detail.draft, html: message.html, identityId: detail.identityId, remoteImages: message.remoteImages },
  };
}

/**
 * Closing must leave the server holding exactly what is on screen: wait for
 * any save in flight, then save again while the content still differs from
 * what the last save wrote. False means the final save failed.
 */
export async function saveBeforeClose(
  autosave: { settle(): Promise<void>; touch(): void; flush(): Promise<void>; readonly failed: boolean },
  current: () => string,
  saved: () => string | null,
): Promise<boolean> {
  for (let attempt = 0; attempt < 20; attempt++) {
    await autosave.settle();
    if (current() === saved()) return true;
    autosave.touch();
    await autosave.flush();
    if (autosave.failed) return false;
  }
  return current() === saved();
}

/**
 * The saved draft of a composer. It belongs to one account: switching the
 * sender leaves the old account's draft untouched and starts a new one, and a
 * save that was in flight for another account cannot bind its result here.
 */
export function createDraftBinding() {
  let ref: DraftRef | null = null;
  let epoch = 0;
  return {
    get ref() {
      return ref;
    },
    get epoch() {
      return epoch;
    },
    /** The draft to replace, delete or remove after sending: only the account's own. */
    forAccount(accountId: string): DraftRef | null {
      return ref && ref.accountId === accountId ? ref : null;
    },
    /** Binds a saved draft unless the sender changed since that save started. */
    adopt(saved: DraftRef | null, startedAtEpoch: number) {
      if (saved && startedAtEpoch === epoch) ref = saved;
    },
    switchAccount(accountId: string) {
      epoch++;
      if (ref && ref.accountId !== accountId) ref = null;
    },
  };
}

/** Deletes the account's own saved draft. "none" when there is nothing to delete, "kept" when the server kept it. */
export async function discardDraft(
  binding: ReturnType<typeof createDraftBinding>,
  accountId: string,
  remove: (draft: DraftRef) => Promise<boolean>,
): Promise<"none" | "deleted" | "kept"> {
  const draft = binding.forAccount(accountId);
  if (!draft) return "none";
  return (await remove(draft)) ? "deleted" : "kept";
}
