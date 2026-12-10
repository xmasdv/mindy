import { isInbox } from "./format";
import { tr } from "#lib/locale.svelte";
import type { Folder } from "./types";

export function canManageFolder(folder: Folder, folders: Folder[]): boolean {
  const delimiter = folder.delimiter;
  return !isInbox(folder) && !folder.role && !folders.some((candidate) =>
    (isInbox(candidate) || !!candidate.role) &&
    (candidate.path === folder.path || (!!delimiter && candidate.path.startsWith(folder.path + delimiter))),
  );
}

export function deletionMessage(account: string, folder: string): string {
  return tr(
    `Delete folder “${folder}” from ${account}? Its contents may be permanently deleted from the server. This cannot be undone.`,
    `¿Eliminar la carpeta “${folder}” de ${account}? Su contenido podría eliminarse permanentemente del servidor. Esta acción no se puede deshacer.`,
  );
}

export async function deleteIfConfirmed(confirmed: boolean, account: string, folder: string, remove: (account: string, folder: string) => Promise<void>): Promise<void> {
  if (confirmed) await remove(account, folder);
}
