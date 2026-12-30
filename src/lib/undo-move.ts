// Pure in-memory session stack for undoable move, archive, junk and Trash actions (#218).
// Holds only backend group ids and folder locations to refresh (never UIDs or message content).
import type { UndoOutcome, UndoRefusal } from "./types";

/** Maximum recent undoable actions kept per session (matches Rust UNDO_CAP). */
export const UNDO_MOVE_CAP = 10;

export interface UndoMoveEntry {
  /** Backend UndoHistory group ids belonging to this single user action. */
  ids: number[];
  /** Accounts involved, so removing an account clears its entries. */
  accounts: string[];
  /** Folders whose unread/total status should be refreshed after undoing. */
  folders: { accountId: string; folder: string }[];
}

export class UndoMoveStack {
  private entries: UndoMoveEntry[] = [];

  get size(): number {
    return this.entries.length;
  }

  peek(): UndoMoveEntry | null {
    return this.entries.length ? this.entries[this.entries.length - 1] : null;
  }

  /** Whether the entry containing `groupId` can still be undone. */
  has(groupId: number): boolean {
    return this.entries.some((e) => e.ids.includes(groupId));
  }

  /** Pushes an undoable action onto the stack; drops the oldest past UNDO_MOVE_CAP. */
  push(entry: UndoMoveEntry): UndoMoveEntry | null {
    const ids = entry.ids.filter((id) => Number.isInteger(id) && id > 0);
    if (!ids.length) return null;
    const normalized: UndoMoveEntry = {
      ids,
      accounts: [...new Set(entry.accounts)],
      folders: entry.folders,
    };
    this.entries.push(normalized);
    while (this.entries.length > UNDO_MOVE_CAP) {
      this.entries.shift();
    }
    return normalized;
  }

  /** Pops the most recent entry (for Ctrl+Z). */
  pop(): UndoMoveEntry | null {
    return this.entries.pop() ?? null;
  }

  /** Removes and returns the entry containing `groupId` (for a toast's Undo button). */
  takeById(groupId: number): UndoMoveEntry | null {
    const index = this.entries.findIndex((e) => e.ids.includes(groupId));
    if (index < 0) return null;
    return this.entries.splice(index, 1)[0];
  }

  /** Drops any entry touching `accountId`. */
  clearAccount(accountId: string): void {
    this.entries = this.entries.filter((e) => !e.accounts.includes(accountId));
  }

  clear(): void {
    this.entries = [];
  }
}

/**
 * Executes an undo entry by calling `run(groupId)` in reverse order and
 * aggregating the outcomes. Returns null when `entry` is null or empty (no-op).
 */
export async function executeUndoEntry(
  entry: UndoMoveEntry | null,
  run: (groupId: number) => Promise<UndoOutcome>,
): Promise<UndoOutcome | null> {
  if (!entry || !entry.ids.length) return null;
  let restored = 0;
  let skipped = 0;
  let refused: UndoRefusal | undefined;
  for (const id of [...entry.ids].reverse()) {
    const outcome = await run(id);
    restored += outcome.restored;
    skipped += outcome.skipped;
    if (outcome.refused && !refused) refused = outcome.refused;
  }
  return refused ? { restored, skipped, refused } : { restored, skipped };
}
