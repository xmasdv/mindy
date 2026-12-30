// Message actions: flags, delete, move, spam, archive. Every action works on REFS resolved once, up
// front, from the rows asked for; row ids are refs, so a list that changes meanwhile can never
// redirect an action to another message. Single-row and batch calls are the same code path.
import { errorKind, errorReason, inSentence, userMessage } from "../errors";
import { t, tp } from "#lib/i18n";
import { toasts } from "../toast.svelte";
import { api } from "../api";
import { folderLabel } from "../format";
import { movePath } from "../drag-move";
import { deleteToastMessage, needsPermanentConfirm, resolveOutcome, resolveUndo } from "../delete-confirm";
import { deleteSummaryMessage } from "../list-actions";
import { crossMoveProgressText, crossMoveSummaryText, emptyTally, tallyResults, targetLabel } from "../move-targets";
import { spamToastMessage } from "../spam";
import { missingRole, RolePromptCancelled } from "../special-folders";
import { UndoToast } from "../undo-toast";
import type { AccountsStore } from "../stores/accounts.svelte";
import type { ListStore } from "../stores/list.svelte";
import type { ReaderStore } from "../stores/reader.svelte";
import type { SelectionStore } from "../stores/selection.svelte";
import type { UiStore } from "../stores/ui.svelte";
import { executeUndoEntry, type UndoMoveEntry, type UndoMoveStack } from "../undo-move";
import { refKey, sameFolder, type DeleteOutcome, type DeleteResult, type Folder, type FlagName, type ListRow, type MoveResult, type SpecialRole } from "../types";
import { byNewest, isActionable, rowAccountId, rowRef, type Group } from "./rows";

/** What the message actions read and write: the list, the selection, the reader, and the account and folder flows they wait on. */
export interface ActionsContext {
  readonly accounts: AccountsStore;
  readonly list: ListStore;
  readonly reader: ReaderStore;
  readonly selection: SelectionStore;
  readonly ui: UiStore;
  readonly undoMoves: UndoMoveStack;
  folderRole(accountId: string, folder: string): string | null;
  ensureRole(accountId: string, role: SpecialRole, load?: boolean): Promise<boolean>;
  askForRole(accountId: string, role: SpecialRole): Promise<boolean>;
  loadFolders(accountId: string): Promise<Folder[]>;
  loadList(): Promise<void>;
  open(key: string): Promise<void>;
  refreshStatus(accountId: string, paths?: string[]): Promise<void>;
  withRole<T>(accountId: string, run: () => Promise<T>): Promise<T>;
}

type Undo = () => void;

/** Human-readable account label for action error toasts: display name when set, otherwise email, falling back to id only if unknown. */
function accountLabel(s: ActionsContext, accountId: string): string {
  const account = s.accounts.items.find((a) => a.id === accountId);
  if (!account) return accountId;
  return account.displayName?.trim() || account.email || accountId;
}

/**
 * The ONE "must sync first" step. Rows that are only display rows (header index, or a list without a
 * generation) have no identity to act on: the list is synced, which replaces them with live rows of the same
 * messages. Resolves true when every requested row is still listed and live; otherwise (a row vanished, or could not be synced) tells the user and nothing is touched.
 */
export async function syncFirst(s: ActionsContext, keys: string[], allowCached = false): Promise<boolean> {
  const listed = () => keys.map((key) => s.list.find(key)).filter((m): m is ListRow => !!m);
  const canAct = (m: ListRow) => (allowCached ? rowRef(m) !== null : isActionable(m));
  // Every requested row must still resolve: rows that vanished are never skipped silently.
  const ready = () => listed().length === keys.length && listed().every(canAct);
  if (ready()) return true;
  if (!listed().every(canAct)) await s.loadList();
  if (ready()) return true;
  toasts.error(s.list.displayOnly ? t("mail.actions.syncFailed") : t("mail.actions.listChanged"));
  return false;
}

/** The refs of the rows (grouped by folder generation) once every row is live (or cached with uidValidity when `allowCached`); null when it could not be made so. Vanished rows are skipped. */
async function groupsOf(s: ActionsContext, keys: string[], allowCached = false): Promise<Group[] | null> {
  const unique = [...new Set(keys)];
  if (!(await syncFirst(s, unique, allowCached))) return null;
  const groups: Group[] = [];
  for (const key of unique) {
    const row = s.list.find(key);
    const ref = allowCached ? rowRef(row) : isActionable(row) ? row.ref : null;
    if (!ref) continue;
    let group = groups.find((g) => sameFolder(g.folder, ref));
    if (!group) {
      group = {
        folder: { accountId: ref.accountId, folder: ref.folder, uidValidity: ref.uidValidity },
        refs: [],
        keys: [],
      };
      groups.push(group);
    }
    group.keys.push(key);
    const conv = row?.state === "live" ? row.conversation : undefined;
    if (conv && conv.members.length > 0) {
      if (conv.count > 1) group.isConversation = true;
      for (const member of conv.members) {
        if (sameFolder(group.folder, member) && !group.refs.some((r) => refKey(r) === refKey(member))) {
          group.refs.push(member);
        }
      }
    } else if (!group.refs.some((r) => refKey(r) === refKey(ref))) {
      group.refs.push(ref);
    }
  }
  return groups;
}

/**
 * The ONE optimistic step: apply now, undo when the call fails. A `stale_folder` refusal (the folder was
 * recreated since the list was read: nothing was changed) is handled here for every action: the list is
 * reloaded so the screen shows the folder as it is now.
 */
async function optimistic<T>(s: ActionsContext, apply: () => Undo, call: () => Promise<T>): Promise<{ ok: true; value: T } | { ok: false; error: unknown }> {
  const undo = apply();
  try {
    return { ok: true, value: await call() };
  } catch (error) {
    undo();
    if (errorKind(error) === "stale_folder") void s.loadList();
    return { ok: false, error };
  }
}

/** Sets a flag on rows (by row id = ref); the undo restores only rows that are still in the list. */
function patchFlag(s: ActionsContext, keys: string[], field: "seen" | "flagged", value: boolean): Undo {
  const before = new Map<string, boolean>();
  for (const key of keys) {
    const m = s.list.find(key);
    if (m) {
      before.set(key, m[field]);
      m[field] = value;
    }
  }
  return () => {
    for (const [key, previous] of before) {
      const m = s.list.find(key);
      if (m) m[field] = previous;
    }
  };
}

/**
 * Takes rows out of the list now. The undo puts back only rows that are still absent and only
 * while the list is the very revision they were removed from (a replaced list already shows the
 * server's truth). `openIndex` is where the open message was, when it was among them.
 */
function removeRows(s: ActionsContext, keys: string[]): { undo: Undo; openIndex: number | null } {
  const removed: { message: ListRow; index: number; accountRev: number }[] = [];
  const gone = new Set(keys);
  const revision = s.list.listRevision;
  const wasSorted = s.list.messages.every((m, idx) => idx === 0 || byNewest(s.list.messages[idx - 1], m) <= 0);
  let openIndex: number | null = null;
  for (const key of keys) {
    const i = s.list.messages.findIndex((m) => m.id === key);
    if (i < 0) continue;
    const message = s.list.messages[i];
    const accountId = rowAccountId(message);
    const accountRev = s.list.accountRevisions.get(accountId) ?? 0;
    s.list.messages.splice(i, 1);
    s.list.total = Math.max(0, s.list.total - 1);
    if (s.list.unified) {
      const accState = s.list.unifiedAccounts.get(accountId);
      if (accState && accState.total !== null) {
        s.list.unifiedAccounts.set(accountId, { ...accState, total: Math.max(0, accState.total - 1) });
      }
    }
    removed.push({ message: JSON.parse(JSON.stringify(message)) as ListRow /* plain copy of the state proxy */, index: i, accountRev });
    if (s.reader.openKey === key) {
      s.reader.close();
      openIndex = i;
    }
    if (s.selection.cursorKey === key) {
      const next = s.list.messages[Math.min(i, s.list.messages.length - 1)];
      s.selection.cursorKey = next ? next.id : null;
    }
  }
  const wasSelected = [...s.selection.selected].filter((key) => gone.has(key));
  s.selection.retain((key) => !gone.has(key));
  if (s.selection.selectionAnchor !== null && gone.has(s.selection.selectionAnchor)) s.selection.selectionAnchor = null;
  return {
    openIndex,
    undo: () => {
      if (revision !== s.list.listRevision) return;
      let restoredAny = false;
      for (const r of [...removed].reverse()) {
        const accountId = rowAccountId(r.message);
        if ((s.list.accountRevisions.get(accountId) ?? 0) !== r.accountRev) continue;
        if (s.list.messages.some((m) => m.id === r.message.id)) continue;
        s.list.messages.splice(Math.min(r.index, s.list.messages.length), 0, r.message);
        s.list.total += 1;
        if (s.list.unified) {
          const accState = s.list.unifiedAccounts.get(accountId);
          if (accState && accState.total !== null) {
            s.list.unifiedAccounts.set(accountId, { ...accState, total: accState.total + 1 });
          }
        }
        restoredAny = true;
      }
      if (restoredAny && (wasSorted || (s.list.unified && s.list.unifiedAccounts.size > 0))) {
        s.list.messages.sort(byNewest);
      }
      // A failed move or delete keeps the user's selection on the rows that came back.
      s.selection.replace([...s.selection.selected, ...wasSelected.filter((key) => s.list.find(key))]);
    },
  };
}

/** After the open message leaves the list, open the one that took its place (or the previous one). */
function openNeighbour(s: ActionsContext, index: number) {
  const next = s.list.messages[Math.min(index, s.list.messages.length - 1)];
  if (!next) return;
  s.selection.cursorKey = next.id;
  void s.open(next.id);
}

// ---------- Undo move, archive, junk and Trash ----------

/** The one Undo toast of each undo stack. */
const undoToasts = new WeakMap<UndoMoveStack, UndoToast>();

function undoToastOf(s: ActionsContext): UndoToast {
  let toast = undoToasts.get(s.undoMoves);
  if (!toast) undoToasts.set(s.undoMoves, (toast = new UndoToast(s.undoMoves)));
  return toast;
}

function refreshUndoFolders(s: ActionsContext, folders: { accountId: string; folder: string }[]) {
  const byAccount = new Map<string, Set<string>>();
  for (const { accountId, folder } of folders) {
    let set = byAccount.get(accountId);
    if (!set) {
      set = new Set();
      byAccount.set(accountId, set);
    }
    set.add(folder);
  }
  for (const [accountId, paths] of byAccount) {
    void s.refreshStatus(accountId, [...paths]);
  }
}

async function runUndoEntry(s: ActionsContext, entry: UndoMoveEntry) {
  s.selection.specialBusy = true;
  try {
    const outcome = await executeUndoEntry(entry, (id) => api.undoMove(id));
    if (!outcome) return;
    if (outcome.refused === "folderChanged") {
      toasts.error(t("undoMove.refusedFolderChanged"));
      return;
    }
    if (outcome.restored > 0 || outcome.skipped > 0) {
      void s.loadList();
      refreshUndoFolders(s, entry.folders);
    }
    if (outcome.restored > 0 && outcome.skipped > 0) {
      toasts.info(tp("undoMove.partial", outcome.restored, { skipped: outcome.skipped }));
    } else if (outcome.restored > 0) {
      toasts.success(tp("undoMove.restored", outcome.restored));
    } else if (outcome.skipped > 0) {
      toasts.info(tp("undoMove.alreadyMoved", outcome.skipped));
    }
  } catch (error) {
    toasts.error(t("undoMove.failed", { reason: userMessage(error) }));
  } finally {
    s.selection.specialBusy = false;
  }
}

/** Undoes the most recent undoable move, archive, junk or Trash action (Ctrl+Z). */
export async function undoLastMove(s: ActionsContext) {
  if (s.selection.batchBusy || s.selection.specialBusy) return;
  const entry = s.undoMoves.pop();
  if (!entry) return;
  undoToastOf(s).sync((id) => undoMoveById(s, id));
  await runUndoEntry(s, entry);
}

/** Undoes a specific session move action from its toast Undo button. */
export async function undoMoveById(s: ActionsContext, groupId: number) {
  if (s.selection.batchBusy || s.selection.specialBusy) return;
  const entry = s.undoMoves.takeById(groupId);
  if (!entry) return;
  await runUndoEntry(s, entry);
}

function recordUndoToast(
  s: ActionsContext,
  text: string,
  ids: number[],
  accounts: string[],
  folders: { accountId: string; folder: string }[],
) {
  const pushed = s.undoMoves.push({ ids, accounts, folders });
  if (!pushed) {
    toasts.success(text);
    return;
  }
  undoToastOf(s).offer(text, pushed.ids[0], (id) => undoMoveById(s, id));
}

// ---------- Flags ----------

/** Marks rows read/unread or starred/unstarred: one implementation for a row or a selection. */
export async function setFlag(s: ActionsContext, keys: string[], field: Extract<FlagName, "seen" | "flagged">, value: boolean) {
  const groups = await groupsOf(s, keys);
  if (!groups) return;
  for (const g of groups) {
    const convAction = field === "seen" ? (value ? "markRead" : "markUnread") : (value ? "flag" : "unflag");
    const result = await optimistic(
      s,
      () => patchFlag(s, g.keys, field, value),
      () => (g.isConversation ? api.conversationAction(g.refs, convAction) : api.setFlag(g.refs, field, value)),
    );
    if (!result.ok) {
      const key = field === "seen"
        ? (value ? "mail.actions.markReadFailed" : "mail.actions.markUnreadFailed")
        : (value ? "mail.actions.flagFailed" : "mail.actions.unflagFailed");
      toasts.error(t(key, { reason: userMessage(result.error) }));
      continue;
    }
    if (field === "seen") {
      void s.refreshStatus(g.folder.accountId, [g.folder.folder]);
      if (!value && s.reader.openKey !== null && g.keys.includes(s.reader.openKey)) s.reader.close();
    }
  }
}

/** Stars every row unless they all are starred already (then unstars them). */
export function toggleFlagged(s: ActionsContext, keys: string[]) {
  const rows = keys.map((k) => s.list.find(k)).filter((m): m is ListRow => !!m);
  if (!rows.length) return Promise.resolve();
  return setFlag(s, keys, "flagged", !rows.every((m) => m.flagged));
}

/** Marks every row unread when they all are read already, else read: one rule for a row or a selection. */
export function toggleRead(s: ActionsContext, keys: string[]) {
  const rows = keys.map((k) => s.list.find(k)).filter((m): m is ListRow => !!m);
  if (!rows.length) return Promise.resolve();
  return setFlag(s, keys, "seen", !rows.every((m) => m.seen));
}

// ---------- Delete ----------

/** Rows waiting for the "delete permanently" confirmation: the exact refs (grouped), nothing else. */
export interface PendingDelete {
  groups: Group[];
  /** How many of those rows are not in Trash: they are moved there, not deleted for good. */
  moved: number;
}

function askPermanent(s: ActionsContext, groups: Group[], inTrash: (g: Group) => boolean = () => true) {
  // Only refs still on screen are asked about; a replaced list has already dropped the prompt.
  const present = groups.filter((g) => g.keys.every((key) => s.list.find(key)));
  const moved = present.filter((g) => !inTrash(g)).reduce((n, g) => n + g.keys.length, 0);
  s.ui.pending = present.length ? { groups: present, moved } : null;
}

/**
 * Delete key / context menu / toolbar: acts on exactly `rows` (what the caller captured: the menu's rows,
 * the open message), or on the whole selection when none are given. Permanent deletes (inside Trash) ask first.
 */
export async function requestDelete(s: ActionsContext, rows: string[] | null = null) {
  const keys = rows ?? [...s.selection.selected];
  const groups = await groupsOf(s, keys, true);
  if (!groups?.length) return;
  // Inside the resolved Trash a delete is permanent: always ask first, even for one message.
  if (needsPermanentConfirm(groups.map((g) => s.folderRole(g.folder.accountId, g.folder.folder)))) {
    askPermanent(s, groups, (g) => s.folderRole(g.folder.accountId, g.folder.folder) === "trash");
    return;
  }
  await deleteGroups(s, groups, false);
}

export async function confirmDelete(s: ActionsContext) {
  const pending = s.ui.pending;
  s.ui.pending = null;
  if (!pending?.groups.length) return;
  await deleteGroups(s, pending.groups, true);
}

/** Deletes the given rows (moves to Trash, or deletes for good inside Trash after confirmation). */
export async function deleteRows(s: ActionsContext, keys: string[], allowPermanent = false) {
  const groups = await groupsOf(s, keys, true);
  if (groups?.length) await deleteGroups(s, groups, allowPermanent);
}

async function deleteGroups(s: ActionsContext, groups: Group[], allowPermanent: boolean) {
  const wasOpen = s.reader.openKey;
  const needConfirm: Group[] = [];
  const moved = { openIndex: null as number | null };
  let deleted = 0;
  let failed = 0;
  let permanentCount = 0;
  let cancelled = false;
  const undoIds: number[] = [];
  const undoAccounts: string[] = [];
  const undoFolders: { accountId: string; folder: string }[] = [];
  let allTrashedUndoable = true;

  const approved: { group: Group; inTrash: boolean }[] = [];
  for (const g of groups) {
    const { accountId, folder } = g.folder;
    // Deleting needs a Trash: ask before anything leaves the list. Inside Trash it deletes for good.
    const inTrash = s.folderRole(accountId, folder) === "trash";
    if (!inTrash && !(await s.ensureRole(accountId, "trash", false))) {
      cancelled = true;
      continue;
    }
    approved.push({ group: g, inTrash });
  }

  const startEpoch = s.list.viewEpoch;
  const active = approved.map(({ group, inTrash }) => {
    for (const key of group.keys) s.list.pendingDeletes.set(key, null);
    const removed = removeRows(s, group.keys);
    moved.openIndex = removed.openIndex ?? moved.openIndex;
    return { group, inTrash, undo: removed.undo };
  });

  if (moved.openIndex !== null && wasOpen !== null && s.reader.openKey === null && !s.list.find(wasOpen)) {
    openNeighbour(s, moved.openIndex);
  }

  type ActiveEntry = (typeof active)[number];
  const clearPending = (keys: string[]) => {
    for (const key of keys) s.list.pendingDeletes.delete(key);
  };
  const rollbackEntry = ({ group, undo }: ActiveEntry) => {
    const suppressed: ListRow[] = [];
    for (const key of group.keys) {
      const liveRow = s.list.pendingDeletes.get(key);
      if (liveRow) suppressed.push(liveRow);
      s.list.pendingDeletes.delete(key);
    }
    if (suppressed.length && s.list.viewEpoch === startEpoch) {
      for (const row of suppressed) {
        if (s.list.messages.some((m) => m.id === row.id)) continue;
        s.list.messages.push(row);
        s.list.total += 1;
        const state = s.list.unifiedAccounts.get(rowAccountId(row));
        if (state && state.total !== null) state.total += 1;
      }
      s.list.messages.sort(byNewest);
      return;
    }
    undo();
  };
  const onSuccess = ({ group, inTrash }: ActiveEntry, value: Awaited<ReturnType<typeof api.deleteMessages>>) => {
    clearPending(group.keys);
    if (group.keys.some((k) => s.list.find(k))) removeRows(s, group.keys);
    const { accountId, folder } = group.folder;
    s.reader.dropDetails(group.refs);
    void s.refreshStatus(accountId, [folder]);
    deleted += group.refs.length;
    // What the server really did decides the message, not where we thought the folder was.
    if (resolveOutcome(value, inTrash) === "deleted") {
      permanentCount += group.refs.length;
    } else {
      const undoId = resolveUndo(value);
      if (undoId !== null) {
        undoIds.push(undoId);
        undoAccounts.push(accountId);
        undoFolders.push({ accountId, folder });
        const trash = s.accounts.folders[accountId]?.find((f) => f.role === "trash");
        if (trash) undoFolders.push({ accountId, folder: trash.path });
      } else {
        allTrashedUndoable = false;
      }
    }
  };
  const onError = (entry: ActiveEntry, e: unknown) => {
    rollbackEntry(entry);
    if (errorKind(e) === "stale_folder") void s.loadList();
    if (e instanceof RolePromptCancelled) {
      cancelled = true;
      return;
    }
    // The server decided this would delete for good: nothing changed, ask the user.
    if (errorKind(e) === "confirm_permanent_delete") {
      needConfirm.push(entry.group);
      return;
    }
    const { accountId, folder } = entry.group.folder;
    failed += entry.group.refs.length;
    toasts.error(t("mail.actions.deleteFailed", { folder, account: accountLabel(s, accountId), reason: userMessage(e) }));
  };

  const runDelete = async (group: Group, inTrash: boolean): Promise<DeleteResult | DeleteOutcome | null> => {
    if (group.isConversation) {
      const res = await api.conversationAction(group.refs, "delete", null, allowPermanent);
      const outcome: DeleteOutcome = inTrash ? "deleted" : "trashed";
      return res?.undo ? { outcome, undo: res.undo } : outcome;
    }
    return api.deleteMessages(group.refs, allowPermanent);
  };

  const settled = await Promise.allSettled(
    active.map(({ group, inTrash }) => runDelete(group, inTrash)),
  );

  const needRole: { entry: ActiveEntry; role: SpecialRole }[] = [];
  for (let i = 0; i < active.length; i++) {
    const entry = active[i];
    const result = settled[i];
    if (result.status === "fulfilled") {
      onSuccess(entry, result.value);
      continue;
    }
    const role = missingRole(result.reason);
    if (role) {
      needRole.push({ entry, role });
      continue;
    }
    onError(entry, result.reason);
  }

  for (const { entry, role } of needRole) {
    const chosen = await s.askForRole(entry.group.folder.accountId, role);
    if (!chosen) {
      rollbackEntry(entry);
      cancelled = true;
      continue;
    }
    try {
      const value = await runDelete(entry.group, entry.inTrash);
      onSuccess(entry, value);
    } catch (e) {
      onError(entry, e);
    }
  }

  if (needConfirm.length) askPermanent(s, needConfirm);
  if (cancelled) toasts.info(t("mail.actions.deleteCancelled"));
  if (deleted) {
    const trashedCount = deleted - permanentCount;
    const text = permanentCount && trashedCount
      ? t("delete.summary.mixed", { trashed: trashedCount, permanent: permanentCount })
      : deleted === 1 && !failed
        ? deleteToastMessage(permanentCount ? "deleted" : "trashed", 1)
        : deleteSummaryMessage(deleted, failed, permanentCount > 0);
    if (failed) toasts.info(text);
    else if (permanentCount === 0 && !cancelled && allTrashedUndoable && undoIds.length > 0) {
      recordUndoToast(s, text, undoIds, undoAccounts, undoFolders);
    } else {
      toasts.success(text);
    }
  }
}

// ---------- Spam ----------

/**
 * Es spam / No es spam on rows: Es spam acts on rows outside Junk (moves to the resolved
 * Junk, asking for it when unknown), No es spam on rows in Junk (back to INBOX). The
 * backend marks read / sets the keywords only when the server allows it.
 */
export async function reportSpam(s: ActionsContext, spam: boolean, keys: string[]) {
  if (s.selection.batchBusy || s.selection.specialBusy) return;
  const wasOpen = s.reader.openKey;
  const all = await groupsOf(s, keys);
  const groups = all?.filter((g) => (s.folderRole(g.folder.accountId, g.folder.folder) === "junk") !== spam);
  if (!groups?.length) return;
  s.selection.specialBusy = true;
  const moved = { openIndex: null as number | null };
  let done = 0;
  let hadError = false;
  const undoIds: number[] = [];
  const undoAccounts: string[] = [];
  const undoFolders: { accountId: string; folder: string }[] = [];
  let allUndoable = true;
  try {
    for (const g of groups) {
      const { accountId, folder } = g.folder;
      if (spam && !(await s.ensureRole(accountId, "junk", false))) {
        toasts.info(t("mail.actions.spamCancelled"));
        hadError = true;
        continue;
      }
      const result = await optimistic(
        s,
        () => {
          const removed = removeRows(s, g.keys);
          moved.openIndex = removed.openIndex ?? moved.openIndex;
          return removed.undo;
        },
        () =>
          s.withRole(accountId, async () =>
            spam && g.isConversation ? await api.conversationAction(g.refs, "junk") : await api.reportSpam(g.refs, spam),
          ),
      );
      if (result.ok) {
        s.reader.dropDetails(g.refs);
        void s.refreshStatus(accountId, [folder, ...(spam ? [] : ["INBOX"])]);
        done += g.refs.length;
        const undoId = resolveUndo(result.value);
        if (undoId !== null) {
          undoIds.push(undoId);
          undoAccounts.push(accountId);
          undoFolders.push({ accountId, folder });
          const destFolder = spam
            ? s.accounts.folders[accountId]?.find((f) => f.role === "junk")?.path
            : "INBOX";
          if (destFolder) undoFolders.push({ accountId, folder: destFolder });
        } else {
          allUndoable = false;
        }
      } else {
        hadError = true;
        if (!(result.error instanceof RolePromptCancelled)) {
          toasts.error(t("mail.actions.updateFailed", { folder, account: accountLabel(s, accountId), reason: userMessage(result.error) }));
        }
      }
    }
    if (moved.openIndex !== null && wasOpen !== null && s.reader.openKey === null && !s.list.find(wasOpen)) openNeighbour(s, moved.openIndex);
  } finally {
    s.selection.specialBusy = false;
  }
  if (done) {
    const text = spamToastMessage(spam, done);
    if (!hadError && allUndoable && undoIds.length > 0) {
      recordUndoToast(s, text, undoIds, undoAccounts, undoFolders);
    } else {
      toasts.success(text);
    }
  }
}

// ---------- Move / archive ----------

export async function moveToSpecial(s: ActionsContext, role: "archive" | "junk", keys: string[]) {
  if (s.selection.batchBusy || s.selection.specialBusy) return;
  const groups = await groupsOf(s, keys);
  if (!groups?.length) return;
  const accounts = [...new Set(groups.map((group) => group.folder.accountId))];
  const epoch = s.list.viewEpoch;
  s.selection.specialBusy = true;
  try {
    for (const accountId of accounts) {
      if (!s.accounts.folders[accountId]) await s.loadFolders(accountId);
      // The user went elsewhere while folders loaded: the move is not theirs any more.
      if (s.selection.batchBusy || epoch !== s.list.viewEpoch) return;
      if (!s.accounts.folders[accountId] && s.accounts.foldersError[accountId]) {
        toasts.error(t("mail.actions.foldersLoadFailed", { account: accountLabel(s, accountId), reason: inSentence(s.accounts.foldersError[accountId]) }));
        continue;
      }
      let target = s.accounts.folders[accountId]?.find((folder) => folder.role === role && folder.selectable);
      if (!target) {
        // Not detected and not mapped: ask which folder it is, then use it.
        if (!(await s.askForRole(accountId, role))) continue;
        if (s.selection.batchBusy || epoch !== s.list.viewEpoch) return;
        target = s.accounts.folders[accountId]?.find((folder) => folder.role === role && folder.selectable);
      }
      if (!target) {
        toasts.error(t(role === "archive" ? "mail.actions.noArchiveFolder" : "mail.actions.noJunkFolder", { account: accountLabel(s, accountId) }));
        continue;
      }
      await moveGroups(
        s,
        accountId,
        target.path,
        groups.filter((group) => group.folder.accountId === accountId),
        role === "archive" ? "archive" : "move",
      );
    }
  } finally {
    s.selection.specialBusy = false;
  }
}

/** Moves rows to `target`, a folder of `accountId` (any account). */
export async function moveRows(s: ActionsContext, accountId: string, target: string, keys: string[]) {
  if (s.selection.batchBusy) return;
  const groups = await groupsOf(s, keys);
  if (groups) await moveGroups(s, accountId, target, groups);
}

async function moveGroups(
  s: ActionsContext,
  accountId: string,
  target: string,
  groups: Group[],
  conversationAction: "move" | "archive" = "move",
) {
  if (s.selection.batchBusy) return;
  const targetFolder = s.accounts.folders[accountId]?.find((f) => f.path === target && f.selectable);
  if (!groups.length || !targetFolder) {
    toasts.error(t("mail.actions.invalidDestination"));
    return;
  }
  // One source folder listed under two generations: its UIDs cannot all be trusted. Refresh instead of moving.
  if (groups.some((g, i) => groups.findIndex((o) => o.folder.accountId === g.folder.accountId && o.folder.folder === g.folder.folder) !== i)) {
    toasts.error(t("mail.actions.listChangedRefresh"));
    void s.loadList();
    return;
  }
  const wasOpen = s.reader.openKey;
  const moved = { openIndex: null as number | null };
  const tally = emptyTally();
  const crossTotal = groups.filter((g) => g.folder.accountId !== accountId).reduce((n, g) => n + g.refs.length, 0);
  let crossDone = 0;
  let sameMoved = 0;
  let sameFailed = false;
  const undoIds: number[] = [];
  const undoAccounts: string[] = [];
  const undoFolders: { accountId: string; folder: string }[] = [];
  let allUndoable = true;
  let progress: number | null = null;
  s.selection.batchBusy = true;
  try {
    for (const g of groups) {
      const source = g.folder;
      if (movePath(source.accountId, accountId) === "cross-account") {
        // Another account's folder: copy then remove, one message at a time.
        const movedRefs = new Set<string>();
        const removedKeys = new Set<string>();
        for (let i = 0; i < g.refs.length; i++) {
          if (crossTotal > 1) {
            const text = crossMoveProgressText(++crossDone, crossTotal);
            if (progress === null) progress = toasts.show("info", text, 120_000);
            else toasts.update(progress, text);
          }
          let results: MoveResult[];
          try {
            results = await api.moveAcrossAccounts([g.refs[i]], accountId, target);
          } catch (e) {
            results = [{ uid: g.refs[i].uid, status: "failed", reason: errorReason(e) }];
          }
          tallyResults(results, tally);
          if (results[0]?.status !== "moved") {
            allUndoable = false;
            continue;
          }
          const undoId = resolveUndo(results[0]);
          if (undoId !== null) {
            undoIds.push(undoId);
            undoAccounts.push(source.accountId, accountId);
            undoFolders.push({ accountId: source.accountId, folder: source.folder }, { accountId, folder: target });
          } else {
            allUndoable = false;
          }
          s.reader.dropDetails([g.refs[i]]);
          movedRefs.add(refKey(g.refs[i]));
          if (!g.isConversation) {
            const removed = removeRows(s, [g.keys[i]]);
            moved.openIndex = removed.openIndex ?? moved.openIndex;
          } else {
            for (const key of g.keys) {
              if (removedKeys.has(key)) continue;
              const row = s.list.find(key);
              const members = row?.state === "live" && row.conversation?.members.length ? row.conversation.members : [g.refs[i]];
              if (members.every((m) => movedRefs.has(refKey(m)))) {
                removedKeys.add(key);
                const removed = removeRows(s, [key]);
                moved.openIndex = removed.openIndex ?? moved.openIndex;
              }
            }
          }
        }
        void s.refreshStatus(source.accountId, [source.folder]);
        void s.refreshStatus(accountId, [target]);
        continue;
      }
      if (source.folder === target) continue;
      const result = await optimistic(
        s,
        () => {
          const removed = removeRows(s, g.keys);
          moved.openIndex = removed.openIndex ?? moved.openIndex;
          return removed.undo;
        },
        async () =>
          g.isConversation
            ? conversationAction === "archive"
              ? await api.conversationAction(g.refs, "archive")
              : await api.conversationAction(g.refs, "move", target)
            : await api.moveMessages(g.refs, target),
      );
      if (result.ok) {
        s.reader.dropDetails(g.refs);
        sameMoved += g.refs.length;
        void s.refreshStatus(source.accountId, [source.folder, target]);
        const undoId = resolveUndo(result.value);
        if (undoId !== null) {
          undoIds.push(undoId);
          undoAccounts.push(source.accountId);
          undoFolders.push({ accountId: source.accountId, folder: source.folder }, { accountId: source.accountId, folder: target });
        } else {
          allUndoable = false;
        }
      } else {
        sameFailed = true;
        allUndoable = false;
        toasts.error(t("mail.actions.moveFailed", { folder: source.folder, account: accountLabel(s, source.accountId), reason: userMessage(result.error) }));
      }
    }
    // The open message was moved away: show the one that took its place, like after a delete.
    if (moved.openIndex !== null && wasOpen !== null && s.reader.openKey === null && !s.list.find(wasOpen)) openNeighbour(s, moved.openIndex);
  } finally {
    s.selection.batchBusy = false;
    if (progress !== null) toasts.dismiss(progress);
  }
  const crossHadFailure = tally.copiedOnly + tally.markedDeleted + tally.removalUnconfirmed + tally.failed > 0;
  if (tally.moved + tally.copiedOnly + tally.markedDeleted + tally.removalUnconfirmed + tally.failed) {
    const email = s.accounts.find(accountId)?.email ?? accountId;
    const summary = crossMoveSummaryText(tally, `${targetLabel(targetFolder)} (${email})`);
    if (!crossHadFailure && !sameFailed && summary.kind === "success" && allUndoable && undoIds.length > 0) {
      recordUndoToast(s, summary.text, undoIds, undoAccounts, undoFolders);
    } else {
      toasts[summary.kind](summary.text);
    }
  } else if (sameMoved) {
    const name = s.accounts.folders[accountId]?.find((f) => f.path === target);
    const text = t("mail.actions.movedTo", { folder: name ? folderLabel(name) : target });
    if (!sameFailed && allUndoable && undoIds.length > 0) {
      recordUndoToast(s, text, undoIds, undoAccounts, undoFolders);
    } else {
      toasts.success(text);
    }
  }
}
