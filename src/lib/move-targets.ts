// Pure helpers for moving messages between folders, including folders of other accounts.
import { folderLabel } from "./format";
import { userMessage } from "./errors";
import type { Account, Folder, MoveResult } from "./types";

export interface MoveTarget {
  accountId: string;
  path: string;
  label: string;
  icon: string;
}

export interface MoveGroup {
  accountId: string;
  /** The account's address (heading in menus). */
  account: string;
  targets: MoveTarget[];
}

/** Folder name as shown in move menus: special folders by role, others by their full path. */
export function targetLabel(f: Folder): string {
  return f.role ? folderLabel(f) : f.delimiter ? f.path.split(f.delimiter).join(" / ") : folderLabel(f);
}

/**
 * Selectable folders of every account that has folders loaded, grouped by account
 * (accounts keep their list order). `exclude` hides the folder the message is already in.
 */
export function moveGroups(
  accounts: Pick<Account, "id" | "email">[],
  folders: Record<string, Folder[] | undefined>,
  exclude?: { accountId: string; folder: string },
): MoveGroup[] {
  const groups: MoveGroup[] = [];
  for (const account of accounts) {
    const targets = (folders[account.id] ?? [])
      .filter((f) => f.selectable && !(exclude && exclude.accountId === account.id && exclude.folder === f.path))
      .map((f) => ({ accountId: account.id, path: f.path, label: targetLabel(f), icon: f.role ?? "folder" }));
    if (targets.length) groups.push({ accountId: account.id, account: account.email, targets });
  }
  return groups;
}

/** A move between two accounts goes through the cross-account path; the same account uses the server MOVE. */
export const isCrossAccount = (sourceAccountId: string, targetAccountId: string) => sourceAccountId !== targetAccountId;

export interface CrossMoveTally {
  moved: number;
  copiedOnly: number;
  markedDeleted: number;
  removalUnconfirmed: number;
  failed: number;
  /** The first reason of each outcome group, so a reason is never attributed to another group. */
  reasons: { copiedOnly?: string; failed?: string };
}

export const emptyTally = (): CrossMoveTally => ({ moved: 0, copiedOnly: 0, markedDeleted: 0, removalUnconfirmed: 0, failed: 0, reasons: {} });

export function tallyResults(results: MoveResult[], into: CrossMoveTally = emptyTally()): CrossMoveTally {
  for (const r of results) {
    into[r.status]++;
    if ((r.status === "copiedOnly" || r.status === "failed") && r.reason) into.reasons[r.status] ??= userMessage(r.reason);
  }
  return into;
}

/** Summary toast text for a cross-account move, and how serious it is. Each reason belongs to its own group. */
export function crossMoveSummary(t: CrossMoveTally, target: string): { en: string; es: string; kind: "success" | "info" | "error" } {
  const en: string[] = [];
  const es: string[] = [];
  const why = (reason?: string) => (reason ? ` (${reason})` : "");
  if (t.moved) {
    en.push(t.moved === 1 ? `1 message moved to ${target}` : `${t.moved} messages moved to ${target}`);
    es.push(t.moved === 1 ? `1 mensaje movido a ${target}` : `${t.moved} mensajes movidos a ${target}`);
  }
  if (t.copiedOnly) {
    en.push(`${t.copiedOnly} copied only, the originals were kept${why(t.reasons.copiedOnly)}`);
    es.push(`${t.copiedOnly} solo copiados, se conservaron los originales${why(t.reasons.copiedOnly)}`);
  }
  if (t.markedDeleted) {
    en.push(`${t.markedDeleted} copied, but the server did not remove the original (it is marked deleted)`);
    es.push(`${t.markedDeleted} copiados, pero el servidor no eliminó el original (quedó marcado como eliminado)`);
  }
  if (t.removalUnconfirmed) {
    en.push(`${t.removalUnconfirmed} copied, but removing the original could not be confirmed (check the source folder)`);
    es.push(`${t.removalUnconfirmed} copiados, pero no se pudo confirmar que el original se eliminó (revisa la carpeta de origen)`);
  }
  if (t.failed) {
    en.push(`${t.failed} failed${why(t.reasons.failed)}`);
    es.push(`${t.failed} fallaron${why(t.reasons.failed)}`);
  }
  const kind = t.failed || t.markedDeleted || t.removalUnconfirmed ? "error" : t.copiedOnly ? "info" : "success";
  return { en: en.join("; "), es: es.join("; "), kind };
}

/** Progress text while several messages are moved one by one. */
export function crossMoveProgress(done: number, total: number): { en: string; es: string } {
  return { en: `Moving message ${done} of ${total}…`, es: `Moviendo mensaje ${done} de ${total}…` };
}
