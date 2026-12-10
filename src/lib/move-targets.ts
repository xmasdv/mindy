// Pure helpers for moving messages between folders, including folders of other accounts.
import { folderLabel } from "./format";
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
  failed: number;
  /** The first failure reason, if any. */
  reason?: string;
}

export function tallyResults(results: MoveResult[], into: CrossMoveTally = { moved: 0, copiedOnly: 0, failed: 0 }): CrossMoveTally {
  for (const r of results) {
    if (r.status === "moved") into.moved++;
    else if (r.status === "copiedOnly") {
      into.copiedOnly++;
      into.reason ??= r.reason ?? undefined;
    } else {
      into.failed++;
      into.reason ??= r.reason ?? undefined;
    }
  }
  return into;
}

/** Summary toast text for a cross-account move, and how serious it is. */
export function crossMoveSummary(t: CrossMoveTally, target: string): { en: string; es: string; kind: "success" | "info" | "error" } {
  const enParts: string[] = [];
  const esParts: string[] = [];
  if (t.moved) {
    enParts.push(t.moved === 1 ? `1 message moved to ${target}` : `${t.moved} messages moved to ${target}`);
    esParts.push(t.moved === 1 ? `1 mensaje movido a ${target}` : `${t.moved} mensajes movidos a ${target}`);
  }
  if (t.copiedOnly) {
    enParts.push(`${t.copiedOnly} copied only (the originals were kept)`);
    esParts.push(`${t.copiedOnly} solo copiados (se conservaron los originales)`);
  }
  if (t.failed) {
    enParts.push(`${t.failed} failed`);
    esParts.push(`${t.failed} fallaron`);
  }
  const why = t.reason ? `: ${t.reason}` : "";
  const kind = t.failed ? "error" : t.copiedOnly ? "info" : "success";
  return {
    en: enParts.join("; ") + (kind === "success" ? "" : why),
    es: esParts.join("; ") + (kind === "success" ? "" : why),
    kind,
  };
}

/** Progress text while several messages are moved one by one. */
export function crossMoveProgress(done: number, total: number): { en: string; es: string } {
  return { en: `Moving message ${done} of ${total}…`, es: `Moviendo mensaje ${done} de ${total}…` };
}
