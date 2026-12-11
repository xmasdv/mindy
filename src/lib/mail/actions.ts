// Message actions: flags, delete, move, spam, archive. Every action works on REFS resolved once, up
// front, from the rows asked for; row ids are refs, so a list that changes meanwhile can never
// redirect an action to another message. Single-row and batch calls are the same code path.
import { errorDetail, errorKind, inSentence, userMessage } from "../errors";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { api } from "../api";
import { folderLabel } from "../format";
import { movePath } from "../drag-move";
import { deleteToastText, needsPermanentConfirm, resolveOutcome } from "../delete-confirm";
import { actionRows, deleteSummary } from "../list-actions";
import { crossMoveProgress, crossMoveSummary, emptyTally, tallyResults, targetLabel } from "../move-targets";
import { spamToastText } from "../spam";
import { RolePromptCancelled } from "../special-folders";
import type { FlagName, MessageRef, MessageSummary, MoveResult } from "../types";
import type { MailStore } from "../store.svelte";
import { groupRefs, isActionable, rowKey, type Group } from "./rows";
import { dropDetails } from "./reader";

type Undo = () => void;

/** Resolves row ids to refs. Rows that vanished are skipped; `refused` counts rows that cannot be acted on (display-only). */
function resolve(s: MailStore, keys: number[]): { entries: { key: number; ref: MessageRef }[]; refused: number } {
  const entries: { key: number; ref: MessageRef }[] = [];
  let refused = 0;
  for (const key of [...new Set(keys)]) {
    const m = s.find(key);
    if (!m) continue;
    if (isActionable(m)) entries.push({ key, ref: m.ref });
    else refused++;
  }
  return { entries, refused };
}

/** Rows without an identity (header index, no generation) are never acted on: refresh the list instead. */
function refuse(s: MailStore) {
  toasts.error(tr("The folder list is out of date. Refresh it and try again. Nothing was changed.", "La lista de la carpeta está desactualizada. Actualízala e inténtalo de nuevo. No se cambió nada."));
  void s.loadList();
}

/** The groups of the rows, or null (after telling the user) when any row cannot be acted on. */
function groupsOf(s: MailStore, keys: number[]): Group[] | null {
  const { entries, refused } = resolve(s, keys);
  if (refused) {
    refuse(s);
    return null;
  }
  return groupRefs(entries);
}

/** The ONE optimistic step: apply now, undo when the call fails. */
async function optimistic<T>(apply: () => Undo, call: () => Promise<T>): Promise<{ ok: true; value: T } | { ok: false; error: unknown }> {
  const undo = apply();
  try {
    return { ok: true, value: await call() };
  } catch (error) {
    undo();
    return { ok: false, error };
  }
}

/** Sets a flag on rows (by row id = ref); the undo restores only rows that are still in the list. */
function patchFlag(s: MailStore, keys: number[], field: "seen" | "flagged", value: boolean): Undo {
  const before = new Map<number, boolean>();
  for (const key of keys) {
    const m = s.find(key);
    if (m) {
      before.set(key, m[field]);
      m[field] = value;
    }
  }
  return () => {
    for (const [key, previous] of before) {
      const m = s.find(key);
      if (m) m[field] = previous;
    }
  };
}

/**
 * Takes rows out of the list now. The undo puts back only rows that are still absent and only
 * while the list is the very revision they were removed from (a replaced list already shows the
 * server's truth). `openIndex` is where the open message was, when it was among them.
 */
function removeRows(s: MailStore, keys: number[]): { undo: Undo; openIndex: number | null } {
  const removed: { message: MessageSummary; index: number }[] = [];
  const revision = s.listRevision;
  let openIndex: number | null = null;
  for (const key of keys) {
    const i = s.messages.findIndex((m) => rowKey(m) === key);
    if (i < 0) continue;
    const message = s.messages[i];
    s.messages.splice(i, 1);
    s.total = Math.max(0, s.total - 1);
    removed.push({ message: JSON.parse(JSON.stringify(message)) as MessageSummary /* plain copy of the state proxy */, index: i });
    if (s.openKey === key) {
      s.closeReader();
      openIndex = i;
    }
    if (s.cursorKey === key) {
      const next = s.messages[Math.min(i, s.messages.length - 1)];
      s.cursorKey = next ? rowKey(next) : null;
    }
  }
  const wasSelected = s.selectedRows.filter((key) => keys.includes(key));
  s.selectedRows = s.selectedRows.filter((key) => !keys.includes(key));
  if (s.selectionAnchor !== null && keys.includes(s.selectionAnchor)) s.selectionAnchor = null;
  return {
    openIndex,
    undo: () => {
      if (revision !== s.listRevision) return;
      for (const r of [...removed].reverse()) {
        if (s.messages.some((m) => rowKey(m) === rowKey(r.message))) continue;
        s.messages.splice(Math.min(r.index, s.messages.length), 0, r.message);
        s.total += 1;
      }
      // A failed move or delete keeps the user's selection on the rows that came back.
      for (const key of wasSelected) if (s.find(key) && !s.selectedRows.includes(key)) s.selectedRows.push(key);
    },
  };
}

/** After the open message leaves the list, open the one that took its place (or the previous one). */
function openNeighbour(s: MailStore, index: number) {
  const next = s.messages[Math.min(index, s.messages.length - 1)];
  if (!next) return;
  s.cursorKey = rowKey(next);
  void s.open(rowKey(next));
}

// ---------- Flags ----------

/** Marks rows read/unread or starred/unstarred: one implementation for a row or a selection. */
export async function setFlag(s: MailStore, keys: number[], field: Extract<FlagName, "seen" | "flagged">, value: boolean) {
  const groups = groupsOf(s, keys);
  if (!groups) return;
  for (const g of groups) {
    const result = await optimistic(() => patchFlag(s, g.keys, field, value), () => api.setFlag(g.refs, field, value));
    if (!result.ok) {
      const text = field === "seen"
        ? tr(`Could not mark as ${value ? "read" : "unread"}: ${userMessage(result.error)}`, `No se pudo marcar como ${value ? "leído" : "no leído"}: ${userMessage(result.error)}`)
        : tr(`Could not ${value ? "flag" : "unflag"} messages: ${userMessage(result.error)}`, `No se pudo ${value ? "destacar" : "quitar el destacado de los"} mensajes: ${userMessage(result.error)}`);
      toasts.error(text);
      continue;
    }
    if (field === "seen") {
      void s.refreshStatus(g.folder.accountId, [g.folder.folder]);
      if (!value && s.openKey !== null && g.keys.includes(s.openKey)) s.closeReader();
    }
  }
}

/** Stars every row unless they all are starred already (then unstars them). */
export function toggleFlagged(s: MailStore, keys: number[]) {
  const rows = keys.map((k) => s.find(k)).filter((m): m is MessageSummary => !!m);
  if (!rows.length) return Promise.resolve();
  return setFlag(s, keys, "flagged", !rows.every((m) => m.flagged));
}

/** Toggles read state of one row. */
export function toggleRead(s: MailStore, key: number) {
  const m = s.find(key);
  return m ? setFlag(s, [key], "seen", !m.seen) : Promise.resolve();
}

// ---------- Delete ----------

/** Rows waiting for the "delete permanently" confirmation: the exact refs (grouped), nothing else. */
export interface PendingDelete {
  groups: Group[];
}

function askPermanent(s: MailStore, groups: Group[]) {
  // Only refs still on screen are asked about; a replaced list has already dropped the prompt.
  const present = groups.filter((g) => g.keys.every((key) => s.find(key)));
  s.pending = present.length ? { groups: present } : null;
}

/**
 * Delete key / context menu / toolbar: acts on the whole selection when `row` is part of it
 * (or there is no row), else on that row. Permanent deletes (inside Trash) ask first.
 */
export function requestDelete(s: MailStore, row: number | null = null, only = false) {
  const keys = row === null ? [...s.selectedRows] : only ? [row] : actionRows(row, s.selectedRows);
  const groups = groupsOf(s, keys);
  if (!groups?.length) return;
  // Inside the resolved Trash a delete is permanent: always ask first, even for one message.
  if (needsPermanentConfirm(groups.map((g) => s.folderRole(g.folder.accountId, g.folder.folder)))) {
    askPermanent(s, groups);
    return;
  }
  void deleteRows(s, keys);
}

export async function confirmDelete(s: MailStore) {
  const pending = s.pending;
  s.pending = null;
  if (!pending?.groups.length) return;
  await deleteGroups(s, pending.groups, true);
}

/** Deletes the given rows (moves to Trash, or deletes for good inside Trash after confirmation). */
export async function deleteRows(s: MailStore, keys: number[], allowPermanent = false) {
  const groups = groupsOf(s, keys);
  if (groups?.length) await deleteGroups(s, groups, allowPermanent);
}

async function deleteGroups(s: MailStore, groups: Group[], allowPermanent: boolean) {
  const wasOpen = s.openKey;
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
      () => {
        const removed = removeRows(s, g.keys);
        moved.openIndex = removed.openIndex ?? moved.openIndex;
        return removed.undo;
      },
      () => s.withRole(accountId, () => api.deleteMessages(g.refs, allowPermanent)),
    );
    if (result.ok) {
      dropDetails(s, g.refs);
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
    // The folder was recreated since the list was read: nothing was deleted; show the real list.
    if (errorKind(e) === "stale_folder") void s.loadList();
    toasts.error(tr(`Could not delete messages in ${folder} (${accountId}): ${userMessage(e)}`, `No se pudieron eliminar los mensajes en ${folder} (${accountId}): ${userMessage(e)}`));
  }
  if (moved.openIndex !== null && wasOpen !== null && s.openKey === null && !s.find(wasOpen)) openNeighbour(s, moved.openIndex);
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
export async function reportSpam(s: MailStore, spam: boolean, keys: number[]) {
  if (s.batchBusy || s.specialBusy) return;
  const wasOpen = s.openKey;
  const all = groupsOf(s, keys);
  const groups = all?.filter((g) => (s.folderRole(g.folder.accountId, g.folder.folder) === "junk") !== spam);
  if (!groups?.length) return;
  s.specialBusy = true;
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
        () => {
          const removed = removeRows(s, g.keys);
          moved.openIndex = removed.openIndex ?? moved.openIndex;
          return removed.undo;
        },
        () => s.withRole(accountId, () => api.reportSpam(g.refs, spam)),
      );
      if (result.ok) {
        dropDetails(s, g.refs);
        void s.refreshStatus(accountId, [folder, ...(spam ? [] : ["INBOX"])]);
        done += g.refs.length;
      } else if (!(result.error instanceof RolePromptCancelled)) {
        toasts.error(tr(`Could not update messages in ${folder} (${accountId}): ${userMessage(result.error)}`, `No se pudieron actualizar los mensajes en ${folder} (${accountId}): ${userMessage(result.error)}`));
      }
    }
    if (moved.openIndex !== null && wasOpen !== null && s.openKey === null && !s.find(wasOpen)) openNeighbour(s, moved.openIndex);
  } finally {
    s.specialBusy = false;
  }
  if (done) {
    const text = spamToastText(spam, done);
    toasts.success(tr(text.en, text.es));
  }
}

// ---------- Move / archive ----------

export async function moveToSpecial(s: MailStore, role: "archive" | "junk", keys: number[]) {
  if (s.batchBusy || s.specialBusy) return;
  const groups = groupsOf(s, keys);
  if (!groups?.length) return;
  const accounts = [...new Set(groups.map((group) => group.folder.accountId))];
  const epoch = s.viewEpoch;
  s.specialBusy = true;
  try {
    for (const accountId of accounts) {
      if (!s.folders[accountId]) await s.loadFolders(accountId);
      // The user went elsewhere while folders loaded: the move is not theirs any more.
      if (s.batchBusy || epoch !== s.viewEpoch) return;
      if (!s.folders[accountId] && s.foldersError[accountId]) {
        toasts.error(tr(`Could not load folders for account ${accountId}: ${inSentence(s.foldersError[accountId])}. Retry loading folders.`, `No se pudieron cargar las carpetas de la cuenta ${accountId}: ${inSentence(s.foldersError[accountId])}. Intenta cargar las carpetas nuevamente.`));
        continue;
      }
      let target = s.folders[accountId]?.find((folder) => folder.role === role && folder.selectable);
      if (!target) {
        // Not detected and not mapped: ask which folder it is, then use it.
        if (!(await s.askForRole(accountId, role))) continue;
        if (s.batchBusy || epoch !== s.viewEpoch) return;
        target = s.folders[accountId]?.find((folder) => folder.role === role && folder.selectable);
      }
      if (!target) {
        toasts.error(tr(`No ${role} folder advertised for account ${accountId}. Configure a ${role} folder on the server and refresh folders.`, `La cuenta ${accountId} no tiene una carpeta de ${role === "archive" ? "archivo" : "correo no deseado"} anunciada. Configúrala en el servidor y actualiza las carpetas.`));
        continue;
      }
      await moveGroups(s, accountId, target.path, groups.filter((group) => group.folder.accountId === accountId));
    }
  } finally {
    s.specialBusy = false;
  }
}

/** Moves rows to `target`, a folder of `accountId` (any account). */
export async function moveRows(s: MailStore, accountId: string, target: string, keys: number[]) {
  if (s.batchBusy) return;
  const groups = groupsOf(s, keys);
  if (groups) await moveGroups(s, accountId, target, groups);
}

async function moveGroups(s: MailStore, accountId: string, target: string, groups: Group[]) {
  if (s.batchBusy) return;
  const targetFolder = s.folders[accountId]?.find((f) => f.path === target && f.selectable);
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
  const wasOpen = s.openKey;
  const moved = { openIndex: null as number | null };
  const tally = emptyTally();
  const crossTotal = groups.filter((g) => g.folder.accountId !== accountId).reduce((n, g) => n + g.refs.length, 0);
  let crossDone = 0;
  let sameMoved = 0;
  let progress: number | null = null;
  s.batchBusy = true;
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
            results = [{ uid: g.refs[i].uid, status: "failed", reason: userMessage(e) }];
          }
          tallyResults(results, tally);
          if (results[0]?.status !== "moved") continue;
          dropDetails(s, [g.refs[i]]);
          const removed = removeRows(s, [g.keys[i]]);
          moved.openIndex = removed.openIndex ?? moved.openIndex;
        }
        void s.refreshStatus(source.accountId, [source.folder]);
        void s.refreshStatus(accountId, [target]);
        continue;
      }
      if (source.folder === target) continue;
      const result = await optimistic(
        () => {
          const removed = removeRows(s, g.keys);
          moved.openIndex = removed.openIndex ?? moved.openIndex;
          return removed.undo;
        },
        () => api.moveMessages(g.refs, target),
      );
      if (result.ok) {
        dropDetails(s, g.refs);
        sameMoved += g.refs.length;
        void s.refreshStatus(source.accountId, [source.folder, target]);
      } else {
        if (errorKind(result.error) === "stale_folder") void s.loadList();
        toasts.error(tr(`Could not move messages in ${source.folder} (${source.accountId}): ${userMessage(result.error)}`, `No se pudieron mover los mensajes en ${source.folder} (${source.accountId}): ${userMessage(result.error)}`));
      }
    }
    // The open message was moved away: show the one that took its place, like after a delete.
    if (moved.openIndex !== null && wasOpen !== null && s.openKey === null && !s.find(wasOpen)) openNeighbour(s, moved.openIndex);
  } finally {
    s.batchBusy = false;
    if (progress !== null) toasts.dismiss(progress);
  }
  if (tally.moved + tally.copiedOnly + tally.markedDeleted + tally.removalUnconfirmed + tally.failed) {
    const email = s.accounts.find((a) => a.id === accountId)?.email ?? accountId;
    const summary = crossMoveSummary(tally, `${targetLabel(targetFolder)} (${email})`);
    toasts[summary.kind](tr(summary.en, summary.es));
  } else if (sameMoved) {
    const name = s.folders[accountId]?.find((f) => f.path === target);
    toasts.success(tr(`Moved to ${name ? folderLabel(name) : target}`, `Movido a ${name ? folderLabel(name) : target}`));
  }
}
