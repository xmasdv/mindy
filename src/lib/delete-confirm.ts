// Pure helpers for permanent deletes: when to ask, what to say, and what the
// backend actually did. Nothing here touches the DOM or the store. (The backend
// refusing to delete for good, or a stale folder, are typed errors: see `errorKind`.)

import { tFor, tp, tpFor } from "./i18n";
import type { DeleteOutcome } from "./types";

/** What the backend did: moved to Trash, or removed for good. */
export type { DeleteOutcome };

/** Deleting inside the (resolved) Trash is permanent; Shift+Delete elsewhere is not supported. */
export function needsPermanentConfirm(roles: (string | null | undefined)[]): boolean {
  return roles.some((role) => role === "trash");
}

/** The confirmation text. */
export function permanentDeleteText(count: number, moved = 0): { title: { en: string; es: string }; message: { en: string; es: string }; confirm: { en: string; es: string } } {
  const messageFor = (locale: "en" | "es-419") => {
    const base = tpFor(locale, "delete.confirm.message", count);
    return moved ? `${base} ${tpFor(locale, "delete.confirm.alsoMoved", moved)}` : base;
  };
  return {
    title: { en: tFor("en", "delete.confirm.title"), es: tFor("es-419", "delete.confirm.title") },
    message: { en: messageFor("en"), es: messageFor("es-419") },
    confirm: { en: tFor("en", "delete.confirm.button", { count }), es: tFor("es-419", "delete.confirm.button", { count }) },
  };
}

/** The backend's answer wins; older answers (none) fall back to where the messages were. */
export function resolveOutcome(result: unknown, wasInTrash: boolean): DeleteOutcome {
  if (result === "trashed" || result === "deleted") return result;
  if (result && typeof result === "object" && "outcome" in result) {
    const outcome = (result as { outcome?: unknown }).outcome;
    if (outcome === "trashed" || outcome === "deleted") return outcome;
  }
  return wasInTrash ? "deleted" : "trashed";
}

/** Extracts an optional backend undo group id from a move, spam, delete or conversation result. */
export function resolveUndo(result: unknown): number | null {
  if (typeof result === "number" && Number.isInteger(result) && result > 0) return result;
  if (result && typeof result === "object" && "undo" in result) {
    const undo = (result as { undo?: unknown }).undo;
    if (typeof undo === "number" && Number.isInteger(undo) && undo > 0) return undo;
  }
  return null;
}

export function deleteToastMessage(outcome: DeleteOutcome, count: number): string {
  return tp(outcome === "deleted" ? "delete.toast.deleted" : "delete.toast.trashed", count);
}

export function deleteToastText(outcome: DeleteOutcome, count: number): { en: string; es: string } {
  const key = outcome === "deleted" ? "delete.toast.deleted" : "delete.toast.trashed";
  return { en: tpFor("en", key, count), es: tpFor("es-419", key, count) };
}
