// Test builders for message identity: rows that carry a `ref` the way the store ingests them,
// server-shaped pages (no identity yet), details that carry their ref, and typed IPC errors.
import type { AppErrorKind } from "./errors";
import { ingest, rowKey } from "./mail/rows";
import type { MessageDetail, MessageRef, MessageSummary } from "./types";

export const ref = (accountId: string, folder: string, uid: number, uidValidity = 1): MessageRef => ({ accountId, folder, uidValidity, uid });

/** A row as the server sends it: no identity yet (a folder list) or with its own location (unified lists). */
export function raw(uid: number, extra: Partial<MessageSummary> = {}): MessageSummary {
  return { uid, subject: `Message ${uid}`, from: [], to: [], date: null, seen: false, flagged: false, answered: false, size: 0, ...extra };
}

/** A unified-list row as the server sends it (carries its own account, folder and generation). */
export const unifiedRaw = (accountId: string, folder: string, uid: number, uidValidity: number | null = 1, extra: Partial<MessageSummary> = {}): MessageSummary =>
  raw(uid, { accountId, folder, uidValidity, ...extra });

/** A live row on screen: ingested with its ref (display-only when `uidValidity` is null). */
export function live(accountId: string, folder: string, uid: number, uidValidity: number | null = 1, extra: Partial<MessageSummary> = {}): MessageSummary {
  return ingest([raw(uid, extra)], { accountId, folder, uidValidity })[0];
}

/** A header-index row: display-only until the server list replaces it. */
export const cachedRow = (accountId: string, folder: string, uid: number, uidValidity: number | null = 1, extra: Partial<MessageSummary> = {}): MessageSummary =>
  live(accountId, folder, uid, uidValidity, { cached: true, ...extra });

export const keysOf = (rows: MessageSummary[]) => rows.map(rowKey);

/** A message detail carrying the ref it was read from (flattened, as the backend sends it). */
export function detailOf(r: MessageRef, extra: Partial<MessageDetail> = {}): MessageDetail {
  return {
    ...r, subject: "s", from: [], to: [], cc: [], replyTo: [], date: null, messageId: null,
    references: [], html: "", text: "", attachments: [], remoteImages: "none", ...extra,
  } as unknown as MessageDetail;
}

/** A typed IPC error as the backend sends it (`{ kind, detail, message }`), thrown as an Error. */
export function typedError(kind: AppErrorKind, message = "", detail?: string): Error {
  return Object.assign(new Error(message), { kind, ...(detail === undefined ? {} : { detail }) });
}

/** Puts the shared store back to an empty state between tests (list, reader, selection, drag, prompts). */
export function resetStore(mail: import("./store.svelte").MailStore) {
  mail.cancelPointerMove();
  mail.closeReader();
  mail.closeCompose();
  mail.messages = [];
  mail.total = 0;
  mail.selectedRows = [];
  mail.selectionAnchor = null;
  mail.cursorKey = null;
  mail.menu = null;
  mail.pending = null;
  mail.quickFilter = "all";
  mail.searchActive = false;
  mail.searchQuery = "";
  mail.listError = null;
  mail.syncError = null;
  mail.listValidity = null;
  mail.unifiedCursor = null;
  mail.unifiedFailures = [];
  mail.detailCache.clear();
  mail.batchBusy = false;
  mail.specialBusy = false;
}
