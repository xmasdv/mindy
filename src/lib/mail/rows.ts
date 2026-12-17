// Row identity for every message list (folder, search, unified, cached).
// A server row (`ServerRow` / `UnifiedRow`) is turned into a list row ONCE, here:
//   - a LIVE row carries `ref: MessageRef`; its id is `refKey(ref)`; actions may target it;
//   - a DISPLAY row (header index, or a list without a generation) has no ref, so nothing can act on it.
// The row id is the ref's own key (a pure function of the identity): there is no id table to grow.
import { refKey, sameFolder, type CachedPage, type FolderRef, type ListRow, type LiveRow, type MessageRef, type RowFields, type ServerRow, type UnifiedRow } from "../types";

/** Where a list was read from, for rows that do not carry their own account, folder or generation. */
export interface RowContext {
  accountId: string;
  folder: string;
  uidValidity: number | null;
}

function build(fields: RowFields, uid: number, where: RowContext, source: "server" | "index"): ListRow {
  const { accountId, folder, uidValidity } = where;
  if (source === "server" && uidValidity !== null) {
    const ref: MessageRef = { accountId, folder, uidValidity, uid };
    return { ...fields, state: "live", id: refKey(ref), ref };
  }
  const id = uidValidity !== null ? refKey({ accountId, folder, uidValidity, uid }) : JSON.stringify(["display", accountId, folder, uid]);
  return { ...fields, state: "display", source: source === "index" ? "index" : "unbound", id, accountId, folder, uid, uidValidity };
}

/** Rows of a folder page (the page says where they live). Without a generation they are display-only. */
export function folderRows(rows: ServerRow[], where: RowContext): ListRow[] {
  return rows.map(({ uid, ...fields }) => build(fields, uid, where, "server"));
}

/** Rows of a unified list or search (each carries its own account, folder and generation). */
export function unifiedRows(rows: UnifiedRow[]): ListRow[] {
  return rows.map(({ uid, accountId, folder, uidValidity, ...fields }) => build(fields, uid, { accountId, folder, uidValidity }, "server"));
}

/** Rows of the header index: display-only (the index keeps no recipients, size or attachments). */
export function indexRows(page: CachedPage | null, accountId: string, folder: string): ListRow[] {
  const where: RowContext = { accountId, folder, uidValidity: page?.uidValidity ?? null };
  return (page?.messages ?? []).map(({ uid, ...fields }) => build({ to: [], size: 0, hasAttachments: false, ...fields }, uid, where, "index"));
}

/** The one rule: a row actions may target is live (it has the identity of a message). */
export function isActionable(m: ListRow | undefined): m is LiveRow {
  return m?.state === "live";
}

/**
 * Returns the MessageRef for a live row or a cached header-index row with a known UIDVALIDITY
 * (which the backend validates via `select_bound`); returns null for unbound rows without a generation.
 */
export function rowRef(m: ListRow | undefined): MessageRef | null {
  if (!m) return null;
  if (m.state === "live") return m.ref;
  if (m.source === "index" && m.uidValidity !== null) {
    return { accountId: m.accountId, folder: m.folder, uidValidity: m.uidValidity, uid: m.uid };
  }
  return null;
}

/** The generation of this row is known (live, or from the index), so it can survive a list replacement. */
export function hasGeneration(m: ListRow): boolean {
  return m.state === "live" || m.source === "index";
}

export const rowUid = (m: ListRow): number => (m.state === "live" ? m.ref.uid : m.uid);
export const rowAccountId = (m: ListRow): string => (m.state === "live" ? m.ref.accountId : m.accountId);
export const rowFolderName = (m: ListRow): string => (m.state === "live" ? m.ref.folder : m.folder);

export function byNewest(a: ListRow, b: ListRow): number {
  const da = a.date ? Date.parse(a.date) : NaN;
  const db = b.date ? Date.parse(b.date) : NaN;
  const aValid = !Number.isNaN(da);
  const bValid = !Number.isNaN(db);
  if (aValid !== bValid) return aValid ? -1 : 1;
  if (aValid && bValid && da !== db) return db - da;
  const uidDiff = rowUid(b) - rowUid(a);
  if (uidDiff !== 0) return uidDiff;
  const aId = rowAccountId(a);
  const bId = rowAccountId(b);
  return aId < bId ? -1 : aId > bId ? 1 : 0;
}

/**
 * The one rule for every list replacement: which row ids survive from `prev` to `next`.
 * A row survives only when its identity (account, folder, UIDVALIDITY, UID) is in both lists;
 * rows without a known generation never survive. State that points at anything else must be dropped.
 */
export function reconcile(prev: ListRow[], next: ListRow[]): Set<string> {
  const before = new Set(prev.filter(hasGeneration).map((m) => m.id));
  return new Set(next.filter(hasGeneration).map((m) => m.id).filter((id) => before.has(id)));
}

/** One folder generation and the refs (and row ids) of the rows selected in it. */
export interface Group {
  folder: FolderRef;
  refs: MessageRef[];
  keys: string[];
  /** True when at least one selected row represents a grouped conversation (`count > 1`). */
  isConversation?: boolean;
}

/** Groups refs by folder generation; a folder listed under two generations makes two groups. */
export function groupRefs(entries: { key: string; ref: MessageRef }[]): Group[] {
  const groups: Group[] = [];
  for (const { key, ref } of entries) {
    let group = groups.find((g) => sameFolder(g.folder, ref));
    if (!group) groups.push((group = { folder: { accountId: ref.accountId, folder: ref.folder, uidValidity: ref.uidValidity }, refs: [], keys: [] }));
    group.refs.push(ref);
    group.keys.push(key);
  }
  return groups;
}
