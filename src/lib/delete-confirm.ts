// Pure helpers for permanent deletes: when to ask, what to say, and what the
// backend actually did. Nothing here touches the DOM or the store. (The backend
// refusing to delete for good, or a stale folder, are typed errors: see `errorKind`.)

import type { DeleteOutcome } from "./types";

/** What the backend did: moved to Trash, or removed for good. */
export type { DeleteOutcome };

/** Deleting inside the (resolved) Trash is permanent; Shift+Delete elsewhere is not supported. */
export function needsPermanentConfirm(roles: (string | null | undefined)[]): boolean {
  return roles.some((role) => role === "trash");
}

/** The confirmation text. */
export function permanentDeleteText(count: number, moved = 0): { title: { en: string; es: string }; message: { en: string; es: string }; confirm: { en: string; es: string } } {
  return {
    title: { en: "Delete permanently?", es: "¿Eliminar definitivamente?" },
    message: {
      en: `Permanently delete ${count} ${count === 1 ? "message" : "messages"}. This can't be undone.${moved ? ` The other ${moved} will be moved to Trash.` : ""}`,
      es: `Eliminar definitivamente ${count} ${count === 1 ? "correo" : "correos"}. No se puede deshacer.${moved ? ` ${moved === 1 ? "El otro se moverá" : `Los otros ${moved} se moverán`} a la papelera.` : ""}`,
    },
    confirm: { en: `Delete ${count}`, es: `Eliminar ${count}` },
  };
}

/** The backend's answer wins; older answers (none) fall back to where the messages were. */
export function resolveOutcome(result: unknown, wasInTrash: boolean): DeleteOutcome {
  if (result === "trashed" || result === "deleted") return result;
  return wasInTrash ? "deleted" : "trashed";
}

export function deleteToastText(outcome: DeleteOutcome, count: number): { en: string; es: string } {
  if (count === 1) {
    return outcome === "deleted"
      ? { en: "Message deleted permanently", es: "Mensaje eliminado permanentemente" }
      : { en: "Moved to Trash", es: "Movido a la papelera" };
  }
  return outcome === "deleted"
    ? { en: `${count} messages deleted permanently`, es: `${count} mensajes eliminados permanentemente` }
    : { en: `${count} messages moved to Trash`, es: `${count} mensajes movidos a la papelera` };
}
