// Test builders for message identity: rows that carry a `ref` the way the store ingests them,
// server-shaped pages (no identity yet), details that carry their ref, and typed IPC errors.
import type { AppErrorKind } from "./errors";
import { SvelteSet } from "svelte/reactivity";
import { folderRows, indexRows } from "./mail/rows";
import type { ListRow, MessageDetail, MessageRef, ServerRow, UnifiedRow } from "./types";

export const ref = (accountId: string, folder: string, uid: number, uidValidity = 1): MessageRef => ({ accountId, folder, uidValidity, uid });

/** A row as the server sends it: no identity yet (a folder list) or with its own location (unified lists). */
export function raw(uid: number, extra: Partial<ServerRow> = {}): ServerRow {
  return { uid, subject: `Message ${uid}`, from: [], to: [], date: null, seen: false, flagged: false, answered: false, hasAttachments: false, size: 0, senderVerified: false, ...extra };
}

/** A unified-list row as the server sends it (carries its own account, folder and generation). */
export const unifiedRaw = (accountId: string, folder: string, uid: number, uidValidity: number | null = 1, extra: Partial<ServerRow> = {}): UnifiedRow => ({
  ...raw(uid, extra),
  accountId,
  folder,
  uidValidity,
});

/** A row on screen as the list builds it: live with its ref (display-only when `uidValidity` is null). */
export function live(accountId: string, folder: string, uid: number, uidValidity: number | null = 1, extra: Partial<ServerRow> = {}): ListRow {
  return folderRows([raw(uid, extra)], { accountId, folder, uidValidity })[0];
}

/** A header-index row: display-only until the server list replaces it. */
export function cachedRow(accountId: string, folder: string, uid: number, uidValidity = 1, extra: Partial<ServerRow> = {}): ListRow {
  const { uid: _uid, to: _to, size: _size, hasAttachments: _has, ...fields } = raw(uid, extra);
  return indexRows({ uidValidity, messages: [{ uid, ...fields }] }, accountId, folder)[0];
}

export const keysOf = (rows: ListRow[]) => rows.map((m) => m.id);

/** A message detail carrying the ref it was read from (flattened, as the backend sends it). */
export function detailOf(r: MessageRef, extra: Partial<MessageDetail> = {}): MessageDetail {
  return {
    ...r, subject: "s", from: [], to: [], cc: [], replyTo: [], date: null, messageId: null,
    references: [], html: "", text: "", attachments: [], remoteImages: "none", trackersBlocked: 0, seen: true, flagged: false, senderState: { kind: "unknown" }, ...extra,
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
  mail.composer.reset();
  mail.list.messages = [];
  mail.list.total = 0;
  mail.selection.selected = new SvelteSet<string>();
  mail.selection.selectionAnchor = null;
  mail.selection.cursorKey = null;
  mail.ui.menu = null;
  mail.ui.pending = null;
  mail.selection.quickFilter = "all";
  mail.selection.keptOpenKey = null;
  mail.list.searchActive = false;
  mail.list.searchQuery = "";
  mail.list.searchMatches = null;
  mail.list.searchComplete = null;
  mail.list.listError = null;
  mail.list.syncError = null;
  mail.list.listValidity = null;
  mail.list.unifiedCursor = null;
  mail.list.conversationCursor = null;
  mail.list.conversationMode = false;
  mail.prefs.conversations = false;
  mail.prefs.listAuthenticityMarker = true;
  mail.list.emptyPage = null;
  mail.list.unifiedFailures = [];
  mail.list.unifiedAccounts.clear();
  mail.list.accountRevisions.clear();
  mail.list.accountSeq.clear();
  mail.list.pendingRefreshAccounts.clear();
  mail.list.pendingDeletes.clear();
  mail.reader.detailCache.clear();
  mail.undoMoves.clear();
  mail.selection.batchBusy = false;
  mail.selection.specialBusy = false;
}

/** Selects rows by id (the selection is always replaced as a whole). */
export function select(mail: import("./store.svelte").MailStore, ids: string[]) {
  mail.selection.selected = new SvelteSet(ids);
}

/** The id of a list row (a row id is its ref's key). */
export const rowKey = (m: ListRow): string => m.id;

/** The ref of a row that must be live. */
export function refOfRow(m: ListRow): MessageRef {
  if (m.state !== "live") throw new Error("expected a live row");
  return m.ref;
}

/** The server UID of a row, live or display. */
export const uidOfRow = (m: ListRow): number => (m.state === "live" ? m.ref.uid : m.uid);
