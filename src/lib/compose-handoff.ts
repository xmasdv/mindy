// Moving a reply from the inline composer to the modal one keeps the work in
// progress: a snapshot is left for the modal composer, which reads it once.
import type { ForwardChip } from "./format";
import type { AttachmentFile, DraftRef } from "./types";

export interface ComposeHandoff {
  html: string;
  identityId: string | null;
  signatureId: string;
  signatureTouched: boolean;
  files: AttachmentFile[];
  forwarded: ForwardChip[];
  /** The server draft saved so far, if any. */
  saved: DraftRef | null;
  /** The composer state key at the last successful save; null when never saved. */
  savedKey: string | null;
  showCcBcc: boolean;
  imagesBlocked: boolean;
  /** The send failed with delivery unknown: the composer shows the warning and asks before sending again. */
  uncertain?: boolean;
  /** The last save could not read its attachments back: they must be read again before sending. */
  attachmentsStale?: boolean;
}

let pending: ComposeHandoff | null = null;

/** Leaves the snapshot for the modal composer that is about to open. */
export function putHandoff(handoff: ComposeHandoff): void {
  pending = handoff;
}

/** The modal composer reads it once when it starts; later composers see none. */
export function takeHandoff(): ComposeHandoff | null {
  const handoff = pending;
  pending = null;
  return handoff;
}
