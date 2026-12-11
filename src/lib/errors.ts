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

/** `userMessage` text that ends a sentence already: drops its final period so a sentence can continue after it. */
export function inSentence(message: string): string {
  return message.replace(/[.。]+\s*$/, "");
}

/**
 * The wording of every `invalid` detail code the backend sends (`pub mod invalid` in `src-tauri/src/error.rs`;
 * a test keeps both lists identical). An `invalid` error without a known detail gets the generic message.
 */
const INVALID_MESSAGES: Record<string, () => string> = {
  account_exists: () => tr("That account is already added.", "Esa cuenta ya está agregada."),
  account_changed: () => tr("This account changed meanwhile. Review it and save again.", "Esta cuenta cambió mientras tanto. Revísala y guarda de nuevo."),
  account_order: () => tr("The new account order is not valid. Refresh and try again.", "El nuevo orden de cuentas no es válido. Actualiza e inténtalo de nuevo."),
  display_name_required: () => tr("Enter a display name.", "Escribe un nombre para mostrar."),
  email_invalid: () => tr("Enter a valid email address.", "Escribe una dirección de correo válida."),
  password_required: () => tr("Enter the password.", "Escribe la contraseña."),
  password_again: () => tr("Enter the password again to use a different server.", "Escribe la contraseña de nuevo para usar otro servidor."),
  google_sign_in: () => tr("Google accounts sign in with Google.", "Las cuentas de Google inician sesión con Google."),
  username_required: () => tr("Enter the username.", "Escribe el nombre de usuario."),
  server_host_required: () => tr("Enter the server host.", "Escribe el servidor."),
  server_port_required: () => tr("Enter the server port.", "Escribe el puerto del servidor."),
  special_folder_duplicate: () => tr("Each special folder needs a different folder.", "Cada carpeta especial necesita una carpeta distinta."),
  special_folder_unknown: () => tr("That folder doesn't exist in this account.", "Esa carpeta no existe en esta cuenta."),
  special_folder_contested: () => tr("This folder is assigned to more than one special role. Fix the special folders first.", "Esta carpeta está asignada a más de un rol especial. Corrige primero las carpetas especiales."),
  folder_invalid: () => tr("That folder name isn't valid.", "Ese nombre de carpeta no es válido."),
  folder_protected: () => tr("That folder is protected or doesn't exist.", "Esa carpeta está protegida o no existe."),
  folder_exists: () => tr("A folder with that name already exists.", "Ya existe una carpeta con ese nombre."),
  folder_server: () => tr("This server doesn't support that folder change.", "Este servidor no admite ese cambio de carpeta."),
  folder_into_itself: () => tr("A folder can't be moved into itself.", "Una carpeta no se puede mover dentro de sí misma."),
  folder_same: () => tr("Choose a different folder.", "Elige una carpeta distinta."),
  messages_one_folder: () => tr("Choose messages from a single folder.", "Elige mensajes de una sola carpeta."),
  rule_account: () => tr("A rule needs an account.", "Una regla necesita una cuenta."),
  rule_name: () => tr("Give the rule a name (up to 100 characters).", "Ponle un nombre a la regla (hasta 100 caracteres)."),
  rule_conditions: () => tr("A rule needs between 1 and 10 conditions.", "Una regla necesita entre 1 y 10 condiciones."),
  rule_condition_value: () => tr("Every condition needs a value (up to 256 characters).", "Cada condición necesita un valor (hasta 256 caracteres)."),
  rule_actions: () => tr("A rule needs between 1 and 10 actions.", "Una regla necesita entre 1 y 10 acciones."),
  rule_move_folder: () => tr("Choose the folder to move to.", "Elige la carpeta de destino."),
  rule_limit: () => tr("This account has too many rules.", "Esta cuenta tiene demasiadas reglas."),
  rule_order: () => tr("The new rule order is not valid. Refresh and try again.", "El nuevo orden de reglas no es válido. Actualiza e inténtalo de nuevo."),
  identity_name: () => tr("That sender name isn't valid.", "Ese nombre de remitente no es válido."),
  identity_address: () => tr("That sender address isn't valid.", "Esa dirección de remitente no es válida."),
  identity_reply_to: () => tr("That reply-to address isn't valid.", "Esa dirección de respuesta no es válida."),
  search_empty: () => tr("Type something to search for or choose a filter.", "Escribe algo para buscar o elige un filtro."),
  search_date: () => tr("The date filter must look like 2025-07-01.", "El filtro de fecha debe verse así: 2025-07-01."),
  attachments_too_big: () => tr("The attachments are too large to send.", "Los adjuntos son demasiado grandes para enviarlos."),
  signature_too_big: () => tr("The signature is too large.", "La firma es demasiado grande."),
};

/** The `invalid` detail codes that have a wording (for the test that compares them with the backend's list). */
export const INVALID_CODES: readonly string[] = Object.keys(INVALID_MESSAGES);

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
      return (detail !== undefined && Object.hasOwn(INVALID_MESSAGES, detail) ? INVALID_MESSAGES[detail]() : null) ?? tr("That request isn't valid.", "La solicitud no es válida.");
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
