// The open message and its body: which row is open, the detail on screen (or loading, or failed),
// the in-memory body cache and the trusted senders. Opening, attachments and trust calls live in
// mail/reader.ts; this store holds only the state and the operations that touch nothing else.
import { SvelteMap } from "svelte/reactivity";
import { refKey, refOf, type MessageDetail, type MessageRef } from "../types";

export class ReaderStore {
  /** Row id of the open message; null when the reader is closed. */
  openKey = $state<string | null>(null);
  /** The ref of the open message (set when it opens; the detail carries the same ref). */
  openRef = $state<MessageRef | null>(null);
  detail = $state<MessageDetail | null>(null);
  detailLoading = $state(false);
  detailError = $state<string | null>(null);
  trustedSenders = $state<string[]>([]);
  /** In-memory only; keyed by `refKey(ref)`, each detail carries its ref. */
  detailCache = new SvelteMap<string, MessageDetail>();
  /**
   * Stale-load guard: every open, remote-image reload and close takes a new value. A load that finishes
   * and finds its token no longer current has been superseded or closed, so it must not write the reader.
   */
  detailToken = 0;
  /** What to do once the body being loaded is on screen (a reply asked for too early); dropped with its load. */
  private afterLoad: { token: number; run: () => void } | null = null;
  /** The pending "mark as read" timer of the open message ("after N seconds" mode). */
  readTimer: ReturnType<typeof setTimeout> | undefined;

  /** Runs `run` when the load in flight shows its message; a superseded or failed load never runs it. */
  whenLoaded(run: () => void) {
    this.afterLoad = { token: this.detailToken, run };
  }

  /** Shows the body that was being loaded. */
  showDetail(detail: MessageDetail) {
    this.detail = detail;
    this.detailLoading = false;
    const after = this.afterLoad;
    this.afterLoad = null;
    if (after?.token === this.detailToken) after.run();
  }

  /** Closes the reader: cancels a pending read, supersedes any load in flight and clears what is shown. */
  close() {
    clearTimeout(this.readTimer);
    this.detailToken++;
    this.openKey = null;
    this.openRef = null;
    this.detail = null;
    this.detailError = null;
    this.detailLoading = false;
  }

  /** Stores a fetched body under its own ref. */
  cacheDetail(detail: MessageDetail) {
    this.detailCache.set(refKey(detail), detail);
  }

  /** Forgets every cached body (trust or untrust changed what the bodies were fetched with). */
  clearCache() {
    this.detailCache.clear();
  }

  /** Forgets the cached bodies of these messages. */
  dropDetails(refs: MessageRef[]) {
    for (const ref of refs) this.detailCache.delete(refKey(ref));
  }

  /** Forgets every cached body the predicate selects (a folder gone, an account removed, a role changed). */
  dropDetailsWhere(test: (ref: MessageRef, detail: MessageDetail) => boolean) {
    for (const [key, detail] of [...this.detailCache]) if (test(refOf(detail), detail)) this.detailCache.delete(key);
  }
}
