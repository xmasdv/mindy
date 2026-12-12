// Message actions: flags, delete, move, spam, archive. Every action works on REFS resolved once, up
// front, from the rows asked for; row ids are refs, so a list that changes meanwhile can never
// redirect an action to another message. Single-row and batch calls are the same code path.
import { errorKind, errorReason, inSentence, userMessage } from "../errors";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { api } from "../api";
import { folderLabel } from "../format";
import { movePath } from "../drag-move";
import { deleteToastText, needsPermanentConfirm, resolveOutcome } from "../delete-confirm";
import { deleteSummary } from "../list-actions";
import { crossMoveProgress, crossMoveSummary, emptyTally, tallyResults, targetLabel } from "../move-targets";
import { spamToastText } from "../spam";
import { RolePromptCancelled } from "../special-folders";
import type { AccountsStore } from "../stores/accounts.svelte";
import type { ListStore } from "../stores/list.svelte";
import type { ReaderStore } from "../stores/reader.svelte";
import type { SelectionStore } from "../stores/selection.svelte";
import type { UiStore } from "../stores/ui.svelte";
import type { Folder, FlagName, ListRow, MessageRef, MoveResult, SpecialRole } from "../types";
import { groupRefs, isActionable, type Group } from "./rows";

/** What the message actions read and write: the list, the selection, the reader, and the account and folder flows they wait on. */
export interface ActionsContext {
  readonly accounts: AccountsStore;
  readonly list: ListStore;
  readonly reader: ReaderStore;
  readonly selection: SelectionStore;
  readonly ui: UiStore;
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

/**
 * The ONE "must sync first" step. Rows that are only display rows (header index, or a list without a
 * generation) have no identity to act on: the list is synced, which replaces them with live rows of the same
 * messages. Resolves true when every requested row is still listed and live; otherwise (a row vanished, or could not be synced) tells the user and nothing is touched.
 */
export async function syncFirst(s: ActionsContext, keys: string[]): Promise<boolean> {
  const listed = () => keys.map((key) => s.list.find(key)).filter((m): m is ListRow => !!m);
  // Every requested row must still resolve: rows that vanished are never skipped silently.
  const ready = () => listed().length === keys.length && listed().every(isActionable);
  if (ready()) return true;
  if (!listed().every(isActionable)) await s.loadList();
  if (ready()) return true;
  toasts.error(s.list.displayOnly
    ? tr("The folder could not be synced, so nothing was changed. Try again when you are online.", "No se pudo sincronizar la carpeta, así que no se cambió nada. Inténtalo de nuevo con conexión.")
    : tr("The list changed before this ran, so nothing was changed.", "La lista cambió antes de ejecutar esto, así que no se cambió nada."));
  return false;
}

/** The refs of the rows (grouped by folder generation) once every row is live; null when it could not be made so. Vanished rows are skipped. */
async function groupsOf(s: ActionsContext, keys: string[]): Promise<Group[] | null> {
  const unique = [...new Set(keys)];
  if (!(await syncFirst(s, unique))) return null;
  const entries: { key: string; ref: MessageRef }[] = [];
  for (const key of unique) {
    const row = s.list.find(key);
    if (isActionable(row)) entries.push({ key, ref: row.ref });
  }
  return groupRefs(entries);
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
  const removed: { message: ListRow; index: number }[] = [];
  const gone = new Set(keys);
  const revision = s.list.listRevision;
  let openIndex: number | null = null;
  for (const key of keys) {
    const i = s.list.messages.findIndex((m) => m.id === key);
    if (i < 0) continue;
    const message = s.list.messages[i];
    s.list.messages.splice(i, 1);
    s.list.total = Math.max(0, s.list.total - 1);
    removed.push({ message: JSON.parse(JSON.stringify(message)) as ListRow /* plain copy of the state proxy */, index: i });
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
      for (const r of [...removed].reverse()) {
        if (s.list.messages.some((m) => m.id === r.message.id)) continue;
        s.list.messages.splice(Math.min(r.index, s.list.messages.length), 0, r.message);
        s.list.total += 1;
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

// ---------- Flags ----------

/** Marks rows read/unread or starred/unstarred: one implementation for a row or a selection. */
export async function setFlag(s: ActionsContext, keys: string[], field: Extract<FlagName, "seen" | "flagged">, value: boolean) {
  const groups = await groupsOf(s, keys);
  if (!groups) return;
  for (const g of groups) {
    const result = await optimistic(s, () => patchFlag(s, g.keys, field, value), () => api.setFlag(g.refs, field, value));
    if (!result.ok) {
      const text = field === "seen"
        ? tr(`Could not mark as ${value ? "read" : "unread"}: ${userMessage(result.error)}`, `No se pudo marcar como ${value ? "leído" : "no leído"}: ${userMessage(result.error)}`)
        : tr(`Could not ${value ? "flag" : "unflag"} messages: ${userMessage(result.error)}`, `No se pudo ${value ? "destacar" : "quitar el destacado de los"} mensajes: ${userMessage(result.error)}`);
      toasts.error(text);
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
  const groups = await groupsOf(s, keys);
  if (!groups?.length) return;
  // Inside the resolved Trash a delete is permanent: always ask first, even for one message.
  if (needsPermanentConfirm(groups.map((g) => s.folderRole(g.folder.accountId, g.folder.folder)))) {
    askPermanent(s, groups, (g) => s.folderRole(g.folder.accountId, g.folder.folder) === "trash");
    return;
  }
  await deleteRows(s, keys);
}

export async function confirmDelete(s: ActionsContext) {
  const pending = s.ui.pending;
  s.ui.pending = null;
  if (!pending?.groups.length) return;
  await deleteGroups(s, pending.groups, true);
}

/** Deletes the given rows (moves to Trash, or deletes for good inside Trash after confirmation). */
export async function deleteRows(s: ActionsContext, keys: string[], allowPermanent = false) {
  const groups = await groupsOf(s, keys);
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
  for (const g of groups) {
    const { accountId, folder } = g.folder;
    // Deleting needs a Trash: ask before anything leaves the list. Inside Trash it deletes for good.
    const inTrash = s.folderRole(accountId, folder) === "trash";
    if (!inTrash && !(await s.ensureRole(accountId, "trash", false))) {
      cancelled = true;
      continue;
    }
    const result = await optimistic(
      s,
      () => {
        const removed = removeRows(s, g.keys);
        moved.openIndex = removed.openIndex ?? moved.openIndex;
        return removed.undo;
      },
      () => s.withRole(accountId, () => api.deleteMessages(g.refs, allowPermanent)),
    );
    if (result.ok) {
      s.reader.dropDetails(g.refs);
      void s.refreshStatus(accountId, [folder]);
      deleted += g.refs.length;
      // What the server really did decides the message, not where we thought the folder was.
      if (resolveOutcome(result.value, inTrash) === "deleted") permanentCount += g.refs.length;
      continue;
    }
    const e = result.error;
    if (e instanceof RolePromptCancelled) {
      cancelled = true;
      continue;
    }
    // The server decided this would delete for good: nothing changed, ask the user.
    if (errorKind(e) === "confirm_permanent_delete") {
      needConfirm.push(g);
      continue;
    }
    failed += g.refs.length;
    toasts.error(tr(`Could not delete messages in ${folder} (${accountId}): ${userMessage(e)}`, `No se pudieron eliminar los mensajes en ${folder} (${accountId}): ${userMessage(e)}`));
  }
  if (moved.openIndex !== null && wasOpen !== null && s.reader.openKey === null && !s.list.find(wasOpen)) openNeighbour(s, moved.openIndex);
  if (needConfirm.length) askPermanent(s, needConfirm);
  if (cancelled) toasts.info(tr("Nothing was deleted: no Trash folder was chosen.", "No se eliminó nada: no se eligió la Papelera."));
  if (deleted) {
    const trashedCount = deleted - permanentCount;
    const text = permanentCount && trashedCount
      ? { en: `${trashedCount} messages moved to Trash; ${permanentCount} deleted permanently`, es: `${trashedCount} mensajes movidos a la papelera; ${permanentCount} eliminados permanentemente` }
      : deleted === 1 && !failed
        ? deleteToastText(permanentCount ? "deleted" : "trashed", 1)
        : deleteSummary(deleted, failed, permanentCount > 0);
    if (failed) toasts.info(tr(text.en, text.es));
    else toasts.success(tr(text.en, text.es));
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
  try {
    for (const g of groups) {
      const { accountId, folder } = g.folder;
      if (spam && !(await s.ensureRole(accountId, "junk", false))) {
        toasts.info(tr("Nothing was moved: no Junk folder was chosen.", "No se movió nada: no se eligió la carpeta de correo no deseado."));
        continue;
      }
      const result = await optimistic(
        s,
        () => {
          const removed = removeRows(s, g.keys);
          moved.openIndex = removed.openIndex ?? moved.openIndex;
          return removed.undo;
        },
        () => s.withRole(accountId, () => api.reportSpam(g.refs, spam)),
      );
      if (result.ok) {
        s.reader.dropDetails(g.refs);
        void s.refreshStatus(accountId, [folder, ...(spam ? [] : ["INBOX"])]);
        done += g.refs.length;
      } else if (!(result.error instanceof RolePromptCancelled)) {
        toasts.error(tr(`Could not update messages in ${folder} (${accountId}): ${userMessage(result.error)}`, `No se pudieron actualizar los mensajes en ${folder} (${accountId}): ${userMessage(result.error)}`));
      }
    }
    if (moved.openIndex !== null && wasOpen !== null && s.reader.openKey === null && !s.list.find(wasOpen)) openNeighbour(s, moved.openIndex);
  } finally {
    s.selection.specialBusy = false;
  }
  if (done) {
    const text = spamToastText(spam, done);
    toasts.success(tr(text.en, text.es));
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
        toasts.error(tr(`Could not load folders for account ${accountId}: ${inSentence(s.accounts.foldersError[accountId])}. Retry loading folders.`, `No se pudieron cargar las carpetas de la cuenta ${accountId}: ${inSentence(s.accounts.foldersError[accountId])}. Intenta cargar las carpetas nuevamente.`));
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
        toasts.error(tr(`No ${role} folder advertised for account ${accountId}. Configure a ${role} folder on the server and refresh folders.`, `La cuenta ${accountId} no tiene una carpeta de ${role === "archive" ? "archivo" : "correo no deseado"} anunciada. Configúrala en el servidor y actualiza las carpetas.`));
        continue;
      }
      await moveGroups(s, accountId, target.path, groups.filter((group) => group.folder.accountId === accountId));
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

async function moveGroups(s: ActionsContext, accountId: string, target: string, groups: Group[]) {
  if (s.selection.batchBusy) return;
  const targetFolder = s.accounts.folders[accountId]?.find((f) => f.path === target && f.selectable);
  if (!groups.length || !targetFolder) {
    toasts.error(tr("Select messages and a valid destination folder.", "Selecciona mensajes y una carpeta de destino válida."));
    return;
  }
  // One source folder listed under two generations: its UIDs cannot all be trusted. Refresh instead of moving.
  if (groups.some((g, i) => groups.findIndex((o) => o.folder.accountId === g.folder.accountId && o.folder.folder === g.folder.folder) !== i)) {
    toasts.error(tr("The list changed; refresh and try again.", "La lista cambió; actualiza e inténtalo de nuevo."));
    void s.loadList();
    return;
  }
  const wasOpen = s.reader.openKey;
  const moved = { openIndex: null as number | null };
  const tally = emptyTally();
  const crossTotal = groups.filter((g) => g.folder.accountId !== accountId).reduce((n, g) => n + g.refs.length, 0);
  let crossDone = 0;
  let sameMoved = 0;
  let progress: number | null = null;
  s.selection.batchBusy = true;
  try {
    for (const g of groups) {
      const source = g.folder;
      if (movePath(source.accountId, accountId) === "cross-account") {
        // Another account's folder: copy then remove, one message at a time.
        for (let i = 0; i < g.refs.length; i++) {
          if (crossTotal > 1) {
            const text = crossMoveProgress(++crossDone, crossTotal);
            if (progress === null) progress = toasts.show("info", tr(text.en, text.es), 120_000);
            else toasts.update(progress, tr(text.en, text.es));
          }
          let results: MoveResult[];
          try {
            results = await api.moveAcrossAccounts([g.refs[i]], accountId, target);
          } catch (e) {
            results = [{ uid: g.refs[i].uid, status: "failed", reason: errorReason(e) }];
          }
          tallyResults(results, tally);
          if (results[0]?.status !== "moved") continue;
          s.reader.dropDetails([g.refs[i]]);
          const removed = removeRows(s, [g.keys[i]]);
          moved.openIndex = removed.openIndex ?? moved.openIndex;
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
        () => api.moveMessages(g.refs, target),
      );
      if (result.ok) {
        s.reader.dropDetails(g.refs);
        sameMoved += g.refs.length;
        void s.refreshStatus(source.accountId, [source.folder, target]);
      } else {
        toasts.error(tr(`Could not move messages in ${source.folder} (${source.accountId}): ${userMessage(result.error)}`, `No se pudieron mover los mensajes en ${source.folder} (${source.accountId}): ${userMessage(result.error)}`));
      }
    }
    // The open message was moved away: show the one that took its place, like after a delete.
    if (moved.openIndex !== null && wasOpen !== null && s.reader.openKey === null && !s.list.find(wasOpen)) openNeighbour(s, moved.openIndex);
  } finally {
    s.selection.batchBusy = false;
    if (progress !== null) toasts.dismiss(progress);
  }
  if (tally.moved + tally.copiedOnly + tally.markedDeleted + tally.removalUnconfirmed + tally.failed) {
    const email = s.accounts.find(accountId)?.email ?? accountId;
    const summary = crossMoveSummary(tally, `${targetLabel(targetFolder)} (${email})`);
    toasts[summary.kind](tr(summary.en, summary.es));
  } else if (sameMoved) {
    const name = s.accounts.folders[accountId]?.find((f) => f.path === target);
    toasts.success(tr(`Moved to ${name ? folderLabel(name) : target}`, `Movido a ${name ? folderLabel(name) : target}`));
  }
}
