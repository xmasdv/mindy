/** Pure helpers for dragging messages onto sidebar folders (pointer-driven, not native DnD). */
import { tp, tpFor } from "./i18n";

export interface DropTarget {
  accountId: string;
  folder: string;
}

/** The sidebar folder under a screen point. With pointer capture events target the row, so this goes by coordinates. */
export function dropTargetAt(
  x: number,
  y: number,
  elementFromPoint: (x: number, y: number) => Element | null = (px, py) => document.elementFromPoint(px, py),
): DropTarget | null {
  const element = elementFromPoint(x, y)?.closest<HTMLElement>("[data-move-account][data-move-folder]");
  const accountId = element?.dataset.moveAccount;
  const folder = element?.dataset.moveFolder;
  return accountId !== undefined && folder !== undefined ? { accountId, folder } : null;
}

/** Same-account moves are one IMAP MOVE; another account needs copy + delete bound to UIDVALIDITY. */
export function movePath(sourceAccountId: string, targetAccountId: string): "same-account" | "cross-account" {
  return sourceAccountId === targetAccountId ? "same-account" : "cross-account";
}

/** The badge text that follows the cursor. */
export function dragBadgeText(count: number, es?: boolean): string {
  return es === undefined ? tp("drag.badge", count) : tpFor(es ? "es-419" : "en", "drag.badge", count);
}
