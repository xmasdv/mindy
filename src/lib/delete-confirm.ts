// Pure helpers for permanent deletes: when to ask, what to say, and what the
// backend actually did. Nothing here touches the DOM or the store.

/** What the backend did: moved to Trash, or removed for good. */
export type DeleteOutcome = "trashed" | "deleted";

/** The backend refused to delete for good without the user's say-so (nothing was changed). */
export function isConfirmPermanent(error: unknown): boolean {
  const text = error instanceof Error ? error.message : typeof error === "string" ? error : "";
  return text.includes("confirm-permanent-delete");
}

/** The backend found the folder is no longer the generation the UIDs were listed under. */
export function isStaleFolder(error: unknown): boolean {
  const text = error instanceof Error ? error.message : typeof error === "string" ? error : "";
  return text.includes("The folder changed on the server");
}

/** Deleting inside the (resolved) Trash is permanent; Shift+Delete elsewhere is not supported. */
export function needsPermanentConfirm(roles: (string | null | undefined)[]): boolean {
  return roles.some((role) => role === "trash");
}

/** The confirmation text. */
export function permanentDeleteText(count: number): { title: { en: string; es: string }; message: { en: string; es: string }; confirm: { en: string; es: string } } {
  return {
    title: { en: "Delete permanently?", es: "¿Eliminar definitivamente?" },
    message: {
      en: `Permanently delete ${count} ${count === 1 ? "message" : "messages"}. This can't be undone.`,
      es: `Eliminar definitivamente ${count} ${count === 1 ? "correo" : "correos"}. No se puede deshacer.`,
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
