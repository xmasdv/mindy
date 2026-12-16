// The open inline composer in the reader (replies and forwards) and any unsent inline replies waiting for it to close.
import { putHandoff, type ComposeHandoff } from "../compose-handoff";
import type { ComposeDraft } from "../format";
import type { MessageRef } from "../types";

/** A message whose send was undone or failed after its composer was gone: it comes back as it was written. */
export interface UnsentMessage {
  draft: ComposeDraft;
  handoff: ComposeHandoff;
  /** Whether the send started from the inline reply composer rather than a compose window. */
  inline?: boolean;
  /** The reader message that hosted the inline composer, so Undo only reopens inline on that same message. */
  hostRef?: MessageRef | null;
}

export class ComposeStore {
  draft = $state<ComposeDraft | null>(null);
  /** Unsent inline messages (undone or failed sends) waiting for the open inline composer to close. */
  private unsent: UnsentMessage[] = [];
  /** Registered by the inline composer: saves its draft and closes it; false when it must stay open. */
  private inlineCloser: (() => Promise<boolean>) | null = null;

  /** Unsent messages waiting, oldest first. */
  get queue(): readonly UnsentMessage[] {
    return this.unsent;
  }

  get inlineOpen() {
    return this.draft !== null;
  }

  openInline(draft: ComposeDraft) {
    this.draft = draft;
  }

  /** Closes the inline composer; an unsent message waiting for it opens next. */
  close(
    canOpenInline: (message: UnsentMessage) => boolean = () => false,
    openInWindow?: (message: UnsentMessage) => void,
  ) {
    this.draft = null;
    const next = this.unsent.shift();
    if (!next) return;
    if (canOpenInline(next)) {
      putHandoff(next.handoff);
      this.openInline(next.draft);
    } else {
      openInWindow?.(next);
    }
  }

  /** Reopens an unsent message in its original mode (falling back to a compose window); returns false when queued behind an open inline composer. */
  restoreUnsent(
    message: UnsentMessage,
    canOpenInline: (message: UnsentMessage) => boolean = () => false,
    openInWindow?: (message: UnsentMessage) => void,
  ): boolean {
    if (message.inline && canOpenInline(message)) {
      if (this.draft) {
        this.unsent.push(message);
        return false;
      }
      putHandoff(message.handoff);
      this.openInline(message.draft);
      return true;
    }
    openInWindow?.(message);
    return true;
  }

  /** Drops the open composer when it writes from `accountId` (the account was removed). */
  discardFor(accountId: string) {
    if (this.draft?.accountId !== accountId) return;
    this.draft = null;
  }

  setInlineCloser(closer: (() => Promise<boolean>) | null) {
    this.inlineCloser = closer;
  }

  /** Registered by the open inline composer: appends an address to its To field. Null when no composer is open. */
  private recipientAdder: ((address: string) => void) | null = null;

  setRecipientAdder(adder: ((address: string) => void) | null) {
    this.recipientAdder = adder;
  }

  /** Adds an address to the To field of the open inline composer. False when no composer is open. */
  addRecipient(address: string): boolean {
    if (!this.recipientAdder) return false;
    this.recipientAdder(address);
    return true;
  }

  /** Saves and closes the inline composer; false when it must stay open. True when there is none. */
  async closeInline(): Promise<boolean> {
    return this.inlineCloser ? this.inlineCloser() : true;
  }

  /** Forgets every composer and waiting message (tests and a full state reset). */
  reset() {
    this.draft = null;
    this.unsent = [];
    this.inlineCloser = null;
  }
}
