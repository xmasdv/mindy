// Typed IPC errors. The backend sends `{ kind, detail?, retryAfter?, message }`
// (Rust `AppError`); `message` is an English diagnostic for logs only. This
// file is the ONLY place user-facing error text lives.

import { tr } from "./locale.svelte";

/** Mirrors Rust `ErrorKind` (snake_case). */
export type AppErrorKind =
  | "stale_folder"
  | "confirm_permanent_delete"
  | "special_folder_missing"
  | "timeout"
  | "network"
  | "auth"
  | "invalid"
  | "not_found"
  | "blocked_attachment"
  | "too_large"
  | "refused"
  | "host_paused"
  | "host_unresponsive"
  | "storage"
  | "unknown";

export interface AppErrorPayload {
  kind: AppErrorKind;
  detail?: string;
  retryAfter?: number;
  message?: string;
}

const KINDS: ReadonlySet<string> = new Set([
  "stale_folder", "confirm_permanent_delete", "special_folder_missing", "timeout", "network", "auth", "invalid",
  "not_found", "blocked_attachment", "too_large", "refused", "host_paused", "host_unresponsive", "storage",
]);

function payload(e: unknown): AppErrorPayload | null {
  if (e && typeof e === "object" && "kind" in e && typeof (e as { kind: unknown }).kind === "string") {
    const p = e as AppErrorPayload;
    return KINDS.has(p.kind) ? p : { ...p, kind: "unknown" };
  }
  return null;
}

/** Plain-string fallback for errors that predate the typed shape (and browser-preview mocks). */
function legacyKind(text: string): { kind: AppErrorKind; detail?: string } {
  if (text.includes("confirm-permanent-delete")) return { kind: "confirm_permanent_delete" };
  const role = /special-folder-missing:(\w+)/.exec(text);
  if (role) return { kind: "special_folder_missing", detail: role[1] };
  if (text.includes("The folder changed on the server")) return { kind: "stale_folder" };
  return { kind: "unknown" };
}

function text(e: unknown): string {
  return e instanceof Error ? e.message : typeof e === "string" ? e : "";
}

export function errorKind(e: unknown): AppErrorKind {
  return payload(e)?.kind ?? legacyKind(text(e)).kind;
}

export function errorDetail(e: unknown): string | undefined {
  const p = payload(e);
  return p ? p.detail : legacyKind(text(e)).detail;
}

/** Seconds until Mindy will retry a paused host, when known. */
export function errorRetryAfter(e: unknown): number | undefined {
  return payload(e)?.retryAfter;
}

function roleName(role: string | undefined): string {
  switch (role) {
    case "trash": return tr("Trash", "Papelera");
    case "junk": return tr("Junk", "Correo no deseado");
    case "drafts": return tr("Drafts", "Borradores");
    case "sent": return tr("Sent", "Enviados");
    case "archive": return tr("Archive", "Archivo");
    default: return role ?? "";
  }
}

/** The text shown to the user for any error. */
export function userMessage(e: unknown): string {
  const detail = errorDetail(e);
  switch (errorKind(e)) {
    case "stale_folder":
      return tr("The folder changed on the server. Refresh the list and try again.", "La carpeta cambió en el servidor. Actualiza la lista e inténtalo de nuevo.");
    case "confirm_permanent_delete":
      return tr("This would delete messages permanently. Confirm to continue.", "Esto eliminaría los correos definitivamente. Confirma para continuar.");
    case "special_folder_missing":
      return tr(`Mindy doesn't know which folder is your ${roleName(detail)}. Choose one in the account settings.`, `Mindy no sabe cuál es tu carpeta ${roleName(detail)}. Elígela en la configuración de la cuenta.`);
    case "timeout":
      return tr("The server took too long to answer. Try again.", "El servidor tardó demasiado en responder. Inténtalo de nuevo.");
    case "network":
      return tr("Could not reach the server. Check your connection.", "No se pudo conectar con el servidor. Revisa tu conexión.");
    case "auth":
      return tr("Sign-in failed. Check your credentials.", "No se pudo iniciar sesión. Revisa tus credenciales.");
    case "invalid":
      return tr("That request isn't valid.", "La solicitud no es válida.");
    case "not_found":
      return tr("It no longer exists.", "Ya no existe.");
    case "blocked_attachment":
      return tr("This attachment was blocked for your safety.", "Este adjunto se bloqueó por tu seguridad.");
    case "too_large":
      return tr("This is too large to open.", "Es demasiado grande para abrirlo.");
    case "refused":
      return tr("The server refused the request.", "El servidor rechazó la solicitud.");
    case "host_paused":
      return tr(`Mindy paused connections to ${detail ?? "the server"} so it doesn't get blocked. Try again later.`, `Mindy pausó las conexiones a ${detail ?? "el servidor"} para que no lo bloqueen. Inténtalo más tarde.`);
    case "host_unresponsive":
      return tr("The server isn't responding. Your IP may be blocked by the host's firewall.", "El servidor no responde. Puede que tu IP esté bloqueada por el firewall del hosting.");
    case "storage":
      return tr("Mindy couldn't save your data on this device.", "Mindy no pudo guardar tus datos en este dispositivo.");
    default:
      return tr("Something went wrong.", "Algo salió mal.");
  }
}
