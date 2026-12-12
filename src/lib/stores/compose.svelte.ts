// Which composer is open (modal or inline in the reader) and the unsent messages waiting for it to close.
import { putHandoff, type ComposeHandoff } from "../compose-handoff";
import type { ComposeDraft } from "../format";

/** A message whose send was undone or failed after its composer was gone: it comes back as it was written. */
export interface UnsentMessage {
  draft: ComposeDraft;
  handoff: ComposeHandoff;
}

export class ComposeStore {
  draft = $state<ComposeDraft | null>(null);
  /** The open composer is the inline one in the reader (replies and forwards) rather than the modal. */
  inline = $state(false);
  /** Unsent messages (undone or failed sends) waiting for the open composer to close. */
  private unsent: UnsentMessage[] = [];
  /** Registered by the inline composer: saves its draft and closes it; false when it must stay open. */
  private inlineCloser: (() => Promise<boolean>) | null = null;

  /** Unsent messages waiting, oldest first. */
  get queue(): readonly UnsentMessage[] {
    return this.unsent;
  }

  get inlineOpen() {
    return this.draft !== null && this.inline;
  }

  openModal(draft: ComposeDraft) {
    this.inline = false;
    this.draft = draft;
  }

  openInline(draft: ComposeDraft) {
    this.inline = true;
    this.draft = draft;
  }

  /** Closes whichever composer is open; an unsent message waiting for it opens next. */
  close() {
    this.draft = null;
    this.inline = false;
    const next = this.unsent.shift();
    if (next) this.openUnsent(next);
  }

  /** Reopens an unsent message in the modal composer; returns false when it was queued behind the open one. */
  restoreUnsent(message: UnsentMessage): boolean {
    if (this.draft) {
      this.unsent.push(message);
      return false;
    }
    this.openUnsent(message);
    return true;
  }

  /** Drops the open composer when it writes from `accountId` (the account was removed). */
  discardFor(accountId: string) {
    if (this.draft?.accountId !== accountId) return;
    this.draft = null;
    this.inline = false;
  }

  setInlineCloser(closer: (() => Promise<boolean>) | null) {
    this.inlineCloser = closer;
  }

  /** Saves and closes the inline composer; false when it must stay open. True when there is none. */
  async closeInline(): Promise<boolean> {
    return this.inlineCloser ? this.inlineCloser() : true;
  }

  /** Forgets every composer and waiting message (tests and a full state reset). */
  reset() {
    this.draft = null;
    this.inline = false;
    this.unsent = [];
    this.inlineCloser = null;
  }

  private openUnsent(message: UnsentMessage) {
    putHandoff(message.handoff);
    this.openModal(message.draft);
  }
}
