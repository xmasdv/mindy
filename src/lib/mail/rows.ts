// Row identity for every message list (folder, search, unified, cached).
// A row carries `ref: MessageRef` set ONCE here, when it enters the list; its row id is the
// interned `refKey(ref)`. A row without a generation has no ref: it is display-only and every
// action refuses it. Nothing in the app keys a row by a bare UID.
import { refKey, sameFolder, type FolderRef, type MessageRef, type MessageSummary } from "../types";

const interned = new Map<string, number>();
let nextId = 1;

function intern(key: string): number {
  let id = interned.get(key);
  if (id === undefined) {
    id = nextId++;
    interned.set(key, id);
  }
  return id;
}

/** The row id of a message ref (stable for the session: the same ref always gets the same id). */
export function keyOfRef(ref: MessageRef): number {
  return intern(refKey(ref));
}

/** Where a list was read from, for rows that do not carry their own account, folder or generation. */
export interface RowContext {
  accountId?: string;
  folder?: string;
  uidValidity?: number | null;
}

/**
 * Gives every row its ref and row id. A row that carries its own location/generation (unified,
 * cached) keeps it; otherwise the list context supplies it. Without a known generation the row
 * is display-only (no ref).
 */
export function ingest(rows: MessageSummary[], context: RowContext = {}): MessageSummary[] {
  return rows.map((m) => {
    const accountId = m.ref?.accountId ?? m.accountId ?? context.accountId;
    const folder = m.ref?.folder ?? m.folder ?? context.folder;
    const validity = m.ref?.uidValidity ?? m.uidValidity ?? context.uidValidity ?? null;
    const ref: MessageRef | undefined =
      accountId !== undefined && folder !== undefined && validity !== null ? { accountId, folder, uidValidity: validity, uid: m.uid } : undefined;
    const rowId = ref ? keyOfRef(ref) : intern(JSON.stringify(["display", accountId ?? "", folder ?? "", m.uid]));
    return { ...m, ref, rowId };
  });
}

/** The row id of a list row. */
export function rowKey(m: MessageSummary): number {
  return m.rowId ?? (m.ref ? keyOfRef(m.ref) : intern(JSON.stringify(["display", m.accountId ?? "", m.folder ?? "", m.uid])));
}

/** A row actions may target: it has an identity and is not a header-index (cached) row. */
export function isActionable(m: MessageSummary | undefined): m is MessageSummary & { ref: MessageRef } {
  return !!m && !!m.ref && !m.cached;
}

export function byNewest(a: MessageSummary, b: MessageSummary): number {
  const da = a.date ? Date.parse(a.date) : NaN;
  const db = b.date ? Date.parse(b.date) : NaN;
  if (!Number.isNaN(da) && !Number.isNaN(db) && da !== db) return db - da;
  return b.uid - a.uid;
}

/**
 * The one rule for every list replacement: which row ids survive from `prev` to `next`.
 * A row survives only when its ref (account, folder, UIDVALIDITY, UID) is in both lists;
 * display-only rows never survive. State that points at anything else must be dropped.
 */
export function reconcile(prev: MessageSummary[], next: MessageSummary[]): Set<number> {
  const before = new Set(prev.filter((m) => m.ref).map(rowKey));
  return new Set(next.filter((m) => m.ref).map(rowKey).filter((key) => before.has(key)));
}

/** One folder generation and the refs (and row ids) of the rows selected in it. */
export interface Group {
  folder: FolderRef;
  refs: MessageRef[];
  keys: number[];
}

/** Groups refs by folder generation; a folder listed under two generations makes two groups. */
export function groupRefs(entries: { key: number; ref: MessageRef }[]): Group[] {
  const groups: Group[] = [];
  for (const { key, ref } of entries) {
    let group = groups.find((g) => sameFolder(g.folder, ref));
    if (!group) groups.push((group = { folder: { accountId: ref.accountId, folder: ref.folder, uidValidity: ref.uidValidity }, refs: [], keys: [] }));
    group.refs.push(ref);
    group.keys.push(key);
  }
  return groups;
}
