// Pure helpers for conversation threading rows, action-ref expansion, and scope copy.
import { tp } from "#lib/i18n";
import { refKey, type ConversationRow, type FolderRef, type ListRow, type LiveRow, type MessageRef, type ThreadKey } from "../types";
import { rowRef } from "./rows";

/** Stable string key for a backend ThreadKey. */
export function threadKeyId(key: ThreadKey): string {
  if (key.kind === "gmail") return `gmail:${key.threadId}`;
  if (key.kind === "server") return `server:${key.root}`;
  return `single:${key.uid}`;
}

/** Converts a backend ConversationRow into a LiveRow for the virtualized message list. */
export function conversationToListRow(row: ConversationRow, folder: FolderRef): LiveRow {
  const latestRef: MessageRef =
    row.members.find((m) => m.uid === row.latest.uid) ??
    row.members[0] ?? {
      accountId: folder.accountId,
      folder: folder.folder,
      uidValidity: folder.uidValidity,
      uid: row.latest.uid,
    };
  const { uid: _uid, ...latestFields } = row.latest;
  return {
    ...latestFields,
    to: row.to ?? [],
    size: 0,
    hasAttachments: row.hasAttachments ?? false,
    seen: !row.unread,
    flagged: row.latest.flagged,
    state: "live",
    id: refKey(latestRef),
    ref: latestRef,
    conversation: {
      key: row.key,
      source: row.source,
      count: row.count,
      members: row.members,
      complete: row.complete,
    },
  };
}

/** Expands list rows to every member MessageRef (deduped by refKey), falling back to rowRef. */
export function expandConversationRefs(rows: ListRow[]): MessageRef[] {
  const out: MessageRef[] = [];
  const seen = new Set<string>();
  const push = (ref: MessageRef) => {
    const key = refKey(ref);
    if (seen.has(key)) return;
    seen.add(key);
    out.push(ref);
  };
  for (const row of rows) {
    if (row.state === "live" && row.conversation && row.conversation.members.length > 0) {
      for (const member of row.conversation.members) push(member);
    } else {
      const ref = rowRef(row);
      if (ref) push(ref);
    }
  }
  return out;
}

/** Total messages affected by an action on the given list rows (summing conversation counts). */
export function conversationScopeCount(rows: ListRow[]): number {
  let total = 0;
  for (const row of rows) {
    total += row.state === "live" ? (row.conversation?.count ?? 1) : 1;
  }
  return total;
}

/** True when at least one row represents a multi-message conversation. */
export function hasGroupedConversation(rows: ListRow[]): boolean {
  return rows.some((row) => row.state === "live" && (row.conversation?.count ?? 1) > 1);
}

/** Human-readable scope copy ("Applies to N messages in Folder"). */
export function actionScopeText(count: number, folder: string): string {
  return tp("conversation.actionScope", count, { count, folder });
}
