// Pure helpers for moving messages between folders, including folders of other accounts.
import { folderLabel } from "./format";
import { userMessage } from "./errors";
import { t, tFor, tpFor, type LocaleCode } from "./i18n";
import { currentLocale } from "./locale.svelte";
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

function crossMoveParts(tally: CrossMoveTally, target: string, locale: LocaleCode): string {
  const parts: string[] = [];
  const why = (reason?: string) => (reason ? ` (${reason})` : "");
  if (tally.moved) parts.push(tpFor(locale, "crossMove.moved", tally.moved, { target }));
  if (tally.copiedOnly) parts.push(tFor(locale, "crossMove.copiedOnly", { count: tally.copiedOnly, why: why(tally.reasons.copiedOnly) }));
  if (tally.markedDeleted) parts.push(tFor(locale, "crossMove.markedDeleted", { count: tally.markedDeleted }));
  if (tally.removalUnconfirmed) parts.push(tFor(locale, "crossMove.removalUnconfirmed", { count: tally.removalUnconfirmed }));
  if (tally.failed) parts.push(tFor(locale, "crossMove.failed", { count: tally.failed, why: why(tally.reasons.failed) }));
  return parts.join("; ");
}

function crossMoveKind(tally: CrossMoveTally): "success" | "info" | "error" {
  return tally.failed || tally.markedDeleted || tally.removalUnconfirmed ? "error" : tally.copiedOnly ? "info" : "success";
}

/** Summary toast text for a cross-account move in the active locale. */
export function crossMoveSummaryText(tally: CrossMoveTally, target: string): { text: string; kind: "success" | "info" | "error" } {
  return { text: crossMoveParts(tally, target, currentLocale()), kind: crossMoveKind(tally) };
}

/** Summary toast text for a cross-account move, and how serious it is. Each reason belongs to its own group. */
export function crossMoveSummary(tally: CrossMoveTally, target: string): { en: string; es: string; kind: "success" | "info" | "error" } {
  return {
    en: crossMoveParts(tally, target, "en"),
    es: crossMoveParts(tally, target, "es-419"),
    kind: crossMoveKind(tally),
  };
}

/** Progress text while several messages are moved one by one, in the active locale. */
export function crossMoveProgressText(done: number, total: number): string {
  return t("crossMove.progress", { done, total });
}

/** Progress text while several messages are moved one by one. */
export function crossMoveProgress(done: number, total: number): { en: string; es: string } {
  return { en: tFor("en", "crossMove.progress", { done, total }), es: tFor("es-419", "crossMove.progress", { done, total }) };
}
