import { isInbox } from "./format";
import { tr } from "#lib/locale.svelte";
import type { Folder, FolderSnapshot } from "./types";

export function canManageFolder(folder: Folder, folders: Folder[]): boolean {
  const delimiter = folder.delimiter;
  return !isInbox(folder) && !folder.role && !folders.some((candidate) =>
    (isInbox(candidate) || !!candidate.role) &&
    (candidate.path === folder.path || (!!delimiter && candidate.path.startsWith(folder.path + delimiter))),
  );
}

export function deletionMessage(account: string, folder: string, hasSubfolders = false): string {
  const base = tr(
    `Delete folder “${folder}” from ${account}? Its contents may be permanently deleted from the server. This cannot be undone.`,
    `¿Eliminar la carpeta “${folder}” de ${account}? Su contenido podría eliminarse permanentemente del servidor. Esta acción no se puede deshacer.`,
  );
  return hasSubfolders
    ? base + " " + tr("It also contains subfolders, which will be deleted with it.", "También contiene subcarpetas, que se eliminarán junto con ella.")
    : base;
}

export async function deleteIfConfirmed(confirmed: boolean, account: string, folder: string, remove: (account: string, folder: string) => Promise<void>): Promise<void> {
  if (confirmed) await remove(account, folder);
}

export type FolderMenuAction = "newSubfolder" | "rename" | "move" | "markRead" | "empty" | "delete";
export interface FolderMenuEntry { action: FolderMenuAction; enabled: boolean }

/** The items of a folder menu, in order. "empty" exists only for Trash and Junk. */
export function folderMenuEntries(folder: Folder, folders: Folder[]): FolderMenuEntry[] {
  const manage = canManageFolder(folder, folders);
  const entries: FolderMenuEntry[] = [
    { action: "newSubfolder", enabled: true },
    { action: "rename", enabled: manage },
    { action: "move", enabled: manage && (canMoveToRoot(folder) || moveTargets(folder, folders).length > 0) },
    { action: "markRead", enabled: folder.selectable },
  ];
  if (folder.role === "trash" || folder.role === "junk") entries.push({ action: "empty", enabled: folder.selectable });
  entries.push({ action: "delete", enabled: manage });
  return entries;
}

const inside = (path: string, parent: string, delimiter: string | null) =>
  path === parent || (!!delimiter && path.startsWith(parent + delimiter));

export function hasSubfolders(folder: Folder, folders: Folder[]): boolean {
  return folders.some((f) => f.path !== folder.path && inside(f.path, folder.path, folder.delimiter));
}

/** Why a folder name cannot be used, or null when it is fine. */
export function folderNameError(name: string, delimiter: string | null): string | null {
  const trimmed = name.trim();
  if (!trimmed) return tr("Enter a name.", "Escribe un nombre.");
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f*%]/.test(trimmed)) return tr("The name contains characters that are not allowed.", "El nombre contiene caracteres no permitidos.");
  if (delimiter && trimmed.includes(delimiter)) return tr(`The name cannot contain “${delimiter}”.`, `El nombre no puede contener «${delimiter}».`);
  return null;
}

/** Full path of a folder called `name` inside `parent` (null = account root). */
export function childPath(parent: Folder | null, name: string, delimiter: string | null): string {
  const leaf = name.trim();
  return parent && delimiter ? parent.path + delimiter + leaf : leaf;
}

/** Full path after renaming `folder` to `name`, staying under the same parent. */
export function renamedPath(folder: Folder, name: string): string {
  const d = folder.delimiter;
  const cut = d ? folder.path.lastIndexOf(d) : -1;
  return cut < 0 || !d ? name.trim() : folder.path.slice(0, cut + d.length) + name.trim();
}

/** The last path segment, the part a rename edits. */
export function folderLeaf(folder: Folder): string {
  const d = folder.delimiter;
  return d ? folder.path.slice(folder.path.lastIndexOf(d) + d.length) : folder.path;
}

/** Parents a folder may be moved under: not itself, its subtree, its current parent or a special folder. */
export function moveTargets(folder: Folder, folders: Folder[]): Folder[] {
  const d = folder.delimiter;
  if (!d) return [];
  const cut = folder.path.lastIndexOf(d);
  const currentParent = cut < 0 ? null : folder.path.slice(0, cut);
  return folders.filter((f) => !inside(f.path, folder.path, d) && f.path !== currentParent && (!f.role || isInbox(f)));
}

/** True when the move would put the folder at the account root. */
export function canMoveToRoot(folder: Folder): boolean {
  const d = folder.delimiter;
  return !!d && folder.path.includes(d);
}

/** What the "empty folder" confirmation is bound to, or null when the server gave no UIDVALIDITY (emptying is then refused). */
export function emptyBinding(snapshot: FolderSnapshot): { count: number; uidValidity: number } | null {
  return snapshot.uidValidity === null ? null : { count: snapshot.count, uidValidity: snapshot.uidValidity };
}

export function emptyMessage(account: string, folder: string, count: number | null): string {
  const n = count === null
    ? tr("all the messages", "todos los mensajes")
    : tr(`${count} message${count === 1 ? "" : "s"}`, `${count} mensaje${count === 1 ? "" : "s"}`);
  return tr(
    `Permanently delete ${n} in “${folder}” from ${account}? This cannot be undone.`,
    `¿Eliminar permanentemente ${n} de «${folder}» en ${account}? Esta acción no se puede deshacer.`,
  );
}

/**
 * The WebView default menu (Back, Reload, Print…) is hidden app-wide except on
 * editable targets, where Cut/Copy/Paste/spelling are useful.
 */
export function allowsNativeContextMenu(target: unknown): boolean {
  let node = target as { nodeType?: number; parentElement?: unknown } | null;
  if (node && node.nodeType === 3) node = node.parentElement as typeof node;
  const el = node as { closest?: (selector: string) => unknown; isContentEditable?: boolean } | null;
  if (!el || typeof el.closest !== "function") return false;
  return el.isContentEditable === true || !!el.closest("input, textarea, [contenteditable=\"\"], [contenteditable=\"true\"], [contenteditable=\"plaintext-only\"]");
}

/** Inside the message body frame the native menu is kept only to copy selected text. */
export function allowsFrameContextMenu(selectedText: string): boolean {
  return selectedText.trim().length > 0;
}
