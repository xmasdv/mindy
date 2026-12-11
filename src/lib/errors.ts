// Typed IPC errors. The backend sends `{ kind, detail?, retryAfter?, message }`
// (Rust `AppError`); `message` is an English diagnostic for logs only. This
// file is the ONLY place user-facing error text lives.

import { tr } from "./locale.svelte";

/**
 * Mirrors Rust `ErrorKind` (snake_case), plus `update_failed`, which only the interface raises (the
 * updater plugin runs in the webview, so its failures never cross IPC) and `unknown` for anything else.
 */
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
  | "update_failed"
  | "unknown";

/** A typed failure carried as data inside a result (a move of a batch, a rule problem, an image that failed, an updater error). */
export interface ErrorReason {
  kind: AppErrorKind;
  detail?: string;
}

/** The kinds of rule problem (`ProblemKind` in rules.rs); a test pins this list to the backend's. */
export const RULE_PROBLEM_KINDS = [
  "set_flag", "no_junk_folder", "find_junk_folder", "move", "marked_deleted", "read_new",
  "no_uid_validity", "unreadable", "no_id", "duplicate_id", "invalid",
] as const;
export type RuleProblemKind = (typeof RULE_PROBLEM_KINDS)[number];

/** A rule problem (`Problem` in rules.rs): its kind, an optional code or folder, and the failure it came from. */
export interface RuleProblem {
  kind: RuleProblemKind;
  detail?: string;
  cause?: ErrorReason;
}

export interface AppErrorPayload extends ErrorReason {
  retryAfter?: number;
  message?: string;
}

const KINDS: ReadonlySet<string> = new Set([
  "stale_folder", "confirm_permanent_delete", "special_folder_missing", "timeout", "network", "auth", "invalid",
  "not_found", "blocked_attachment", "too_large", "refused", "host_paused", "host_unresponsive", "storage", "update_failed",
]);

function payload(e: unknown): AppErrorPayload | null {
  if (e && typeof e === "object" && "kind" in e && typeof (e as { kind: unknown }).kind === "string") {
    const p = e as AppErrorPayload;
    return KINDS.has(p.kind) ? p : { ...p, kind: "unknown" };
  }
  return null;
}

export function errorKind(e: unknown): AppErrorKind {
  return payload(e)?.kind ?? "unknown";
}

export function errorDetail(e: unknown): string | undefined {
  return payload(e)?.detail;
}

/** The typed reason of a thrown error, to carry it as data (e.g. a failed move inside a batch result). */
export function errorReason(e: unknown): ErrorReason {
  const detail = errorDetail(e);
  return detail === undefined ? { kind: errorKind(e) } : { kind: errorKind(e), detail };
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
  check_minutes: () => tr("Choose 1, 3, 5 or 10 minutes.", "Elige 1, 3, 5 o 10 minutos."),
  rule_not_found: () => tr("That rule no longer exists.", "Esa regla ya no existe."),
  identity_not_found: () => tr("That sender identity no longer exists.", "Esa identidad de remitente ya no existe."),
  sender_invalid: () => tr("The sender address isn't valid.", "La dirección del remitente no es válida."),
  recipient_invalid: () => tr("One of the recipients isn't a valid address.", "Uno de los destinatarios no es una dirección válida."),
  recipient_required: () => tr("Add at least one recipient.", "Agrega al menos un destinatario."),
  server_name_invalid: () => tr("That server name isn't valid.", "Ese nombre de servidor no es válido."),
  folder_not_emptyable: () => tr("Only Trash and Junk can be emptied.", "Solo se pueden vaciar Papelera y Correo no deseado."),
  message_in_trash: () => tr("The message is already in the Trash.", "El correo ya está en la Papelera."),
  attachment_not_found: () => tr("That attachment no longer exists.", "Ese adjunto ya no existe."),
  attachment_unreadable: () => tr("Can't attach that file.", "No se puede adjuntar ese archivo."),
  browser_open: () => tr("Couldn't open the browser.", "No se pudo abrir el navegador."),
  draft_foreign_account: () => tr("That draft belongs to another account; it was kept.", "Ese borrador pertenece a otra cuenta; se conservó."),
  draft_not_in_folder: () => tr("That message isn't in this account's Drafts folder.", "Ese mensaje no está en la carpeta Borradores de esta cuenta."),
  signature_name_required: () => tr("Give the signature a name.", "Ponle un nombre a la firma."),
  signature_name_too_long: () => tr("The signature name is too long.", "El nombre de la firma es demasiado largo."),
  image_unreadable: () => tr("That image can't be read.", "No se puede leer esa imagen."),
  image_too_big: () => tr("That image is too large.", "Esa imagen es demasiado grande."),
  image_unsupported: () => tr("Use a PNG, JPEG, GIF or WebP image.", "Usa una imagen PNG, JPEG, GIF o WebP."),
  save_location: () => tr("Can't save to that location.", "No se puede guardar en esa ubicación."),
  open_failed: () => tr("Couldn't open the file.", "No se pudo abrir el archivo."),
  notification_failed: () => tr("Couldn't show the notification.", "No se pudo mostrar la notificación."),
  signature_not_found: () => tr("That signature no longer exists.", "Esa firma ya no existe."),
  signature_default_kind: () => tr("That default type isn't valid.", "Ese tipo predeterminado no es válido."),
  language_unsupported: () => tr("That language isn't supported.", "Ese idioma no está disponible."),
};

/** Why a connection failed (`network` details, from `io::ErrorKind` or a timeout in the backend). */
export const NETWORK_MESSAGES: Record<string, () => string> = {
  no_answer: () => tr("The server didn't answer. Check the server name, the port and your connection.", "El servidor no respondió. Revisa el nombre del servidor, el puerto y tu conexión."),
  refused: () => tr("The server refused the connection. Check the port and the security setting.", "El servidor rechazó la conexión. Revisa el puerto y la seguridad."),
  reset: () => tr("The connection to the server was interrupted. Try again.", "Se interrumpió la conexión con el servidor. Inténtalo de nuevo."),
  tls: () => tr("The secure connection could not be established. Check the security setting and the server's certificate.", "No se pudo establecer la conexión segura. Revisa la seguridad y el certificado del servidor."),
};

/** What a server refusal needs (`refused` details: the capability the server lacks). */
export const REFUSED_MESSAGES: Record<string, () => string> = {
  needs_uidplus: () => tr("This server doesn't support UIDPLUS, which Mindy needs to do this safely.", "Este servidor no admite UIDPLUS, que Mindy necesita para hacerlo con seguridad."),
  needs_move: () => tr("This server doesn't support moving messages between folders.", "Este servidor no admite mover mensajes entre carpetas."),
  needs_move_or_uidplus: () => tr("This server supports neither MOVE nor UIDPLUS, so Mindy can't move messages safely.", "Este servidor no admite MOVE ni UIDPLUS, así que Mindy no puede mover mensajes con seguridad."),
  needs_special_use: () => tr("This server doesn't say which folder is which, so choose the special folders yourself.", "Este servidor no indica qué carpeta es cada una; elige tú las carpetas especiales."),
};

/** What no longer exists (`not_found` details). */
export const NOT_FOUND_MESSAGES: Record<string, () => string> = {
  message: () => tr("That message no longer exists.", "Ese mensaje ya no existe."),
  identity: () => tr("That sender identity no longer exists.", "Esa identidad de remitente ya no existe."),
};

/** Why an attachment was blocked (`blocked_attachment` details). */
export const BLOCKED_MESSAGES: Record<string, () => string> = {
  antivirus: () => tr("Your antivirus blocked this file.", "Tu antivirus bloqueó este archivo."),
  policy: () => tr("Windows security policy blocked this file.", "La política de seguridad de Windows bloqueó este archivo."),
  windows: () => tr("Windows blocked this file.", "Windows bloqueó este archivo."),
  unverified: () => tr("The file couldn't be verified, so it was removed.", "No se pudo verificar el archivo, así que se eliminó."),
  undeletable: () => tr("Blocked, and Mindy couldn't remove it. Delete it manually.", "Bloqueado, y Mindy no pudo eliminarlo. Bórralo manualmente."),
  dangerous_type: () => tr("This file type can run code, so Mindy won't open it.", "Este tipo de archivo puede ejecutar código; Mindy no lo abre."),
};

/** Why a signature image could not be embedded or optimized (`kind`; `detail` is a media type or an image count). */
export type ImageFailureKind =
  | "not_supported" | "content_mismatch" | "unreadable" | "dimensions" | "optimize_failed" | "malformed" | "timeout"
  | "network" | "refused" | "too_large" | "size_limit" | "tag_too_large" | "too_many_images";

/** A signature image that failed: where it was and why. */
export interface ImageFailure {
  url: string;
  kind: ImageFailureKind;
  detail?: string;
}

const IMAGE_FAILURES: Record<ImageFailureKind, (detail?: string) => string> = {
  not_supported: (d) => (d ? tr(`Images of type ${d} aren't supported.`, `No se admiten imágenes de tipo ${d}.`) : tr("That image type isn't supported.", "Ese tipo de imagen no se admite.")),
  content_mismatch: () => tr("The file isn't the kind of image it claims to be.", "El archivo no es del tipo de imagen que dice ser."),
  unreadable: () => tr("The image can't be read.", "No se puede leer la imagen."),
  dimensions: () => tr("The image dimensions are not valid.", "Las dimensiones de la imagen no son válidas."),
  optimize_failed: () => tr("The image couldn't be optimized.", "No se pudo optimizar la imagen."),
  malformed: () => tr("The image address isn't valid.", "La dirección de la imagen no es válida."),
  timeout: () => tr("The image took too long to download.", "La imagen tardó demasiado en descargarse."),
  network: () => tr("The image couldn't be downloaded.", "No se pudo descargar la imagen."),
  refused: () => tr("The image server refused the download.", "El servidor de la imagen rechazó la descarga."),
  too_large: () => tr("The image is too large.", "La imagen es demasiado grande."),
  size_limit: () => tr("The signature has too much image data.", "La firma tiene demasiados datos de imágenes."),
  tag_too_large: () => tr("An image tag is too large.", "Una etiqueta de imagen es demasiado grande."),
  too_many_images: (d) => (d ? tr(`The signature has too many images (${d}).`, `La firma tiene demasiadas imágenes (${d}).`) : tr("The signature has too many images.", "La firma tiene demasiadas imágenes.")),
};

/** The text of a failed signature image; an http:// image is also reported as removed on save. */
export function imageFailureMessage(f: ImageFailure): string {
  const why = (Object.hasOwn(IMAGE_FAILURES, f.kind) ? IMAGE_FAILURES[f.kind](f.detail) : tr("Something went wrong.", "Algo salió mal."));
  return /^http:\/\//i.test(f.url.trim()) ? `${why} ${tr("Images over http:// are removed when the signature is saved.", "Las imágenes http:// se quitan al guardar la firma.")}` : why;
}

/** Qualifiers of a failure inside a batch result, whatever its kind. */
export const QUALIFIER_MESSAGES: Record<string, () => string> = {
  not_attempted: () => tr("Not attempted because an earlier step stopped.", "No se intentó porque un paso anterior se detuvo."),
  copy_unconfirmed: () => tr("The connection broke while the copy was being stored; it may exist.", "Se cortó la conexión mientras se guardaba la copia; puede que exista."),
};

/** The `invalid` detail codes that have a wording (for the test that compares them with the backend's list). */
export const INVALID_CODES: readonly string[] = Object.keys(INVALID_MESSAGES);

/** The wording of each rule problem; `detail` is the folder or flag it names. */
export const RULE_PROBLEMS: Record<Exclude<RuleProblemKind, "invalid">, (detail?: string) => string> = {
  set_flag: () => tr("Couldn't mark the messages.", "No se pudieron marcar los correos."),
  no_junk_folder: () => tr("This account has no Junk folder.", "Esta cuenta no tiene carpeta de correo no deseado."),
  find_junk_folder: () => tr("Couldn't look up the Junk folder.", "No se pudo ubicar la carpeta de correo no deseado."),
  move: (d) => d ? tr(`Couldn't move the messages to "${d}".`, `No se pudieron mover los correos a «${d}».`) : tr("Couldn't move the messages.", "No se pudieron mover los correos."),
  marked_deleted: (d) => d ? tr(`The messages were copied to "${d}" but are still in the Inbox, marked as deleted.`, `Los correos se copiaron a «${d}», pero siguen en la bandeja de entrada marcados como eliminados.`) : tr("The messages were copied but are still in the Inbox, marked as deleted.", "Los correos se copiaron, pero siguen en la bandeja de entrada marcados como eliminados."),
  read_new: () => tr("Couldn't read the new messages.", "No se pudieron leer los correos nuevos."),
  no_uid_validity: () => tr("The server didn't identify the folder, so nothing was changed.", "El servidor no identificó la carpeta, así que no se cambió nada."),
  unreadable: () => tr("This rule can't be read.", "No se puede leer esta regla."),
  no_id: () => tr("This rule has no identifier.", "Esta regla no tiene identificador."),
  duplicate_id: () => tr("Another rule has the same identifier.", "Otra regla tiene el mismo identificador."),
};

/** A rule problem's text: its own wording, followed by the failure it came from when it names one. */
export function problemMessage(p: RuleProblem): string {
  const own = p.kind === "invalid" ? userMessage({ kind: "invalid", detail: p.detail }) : RULE_PROBLEMS[p.kind](p.detail);
  return p.cause ? `${inSentence(own)}: ${userMessage(p.cause)}` : own;
}

function worded(map: Record<string, () => string>, detail: string | undefined): string | null {
  return detail !== undefined && Object.hasOwn(map, detail) ? map[detail]() : null;
}

/** The text shown to the user for any error. */
export function userMessage(e: unknown): string {
  const detail = errorDetail(e);
  const qualified = worded(QUALIFIER_MESSAGES, detail);
  if (qualified) return qualified;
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
      return worded(NETWORK_MESSAGES, detail) ?? tr("Could not reach the server. Check your connection.", "No se pudo conectar con el servidor. Revisa tu conexión.");
    case "auth":
      return tr("Sign-in failed. Check your credentials.", "No se pudo iniciar sesión. Revisa tus credenciales.");
    case "invalid":
      return worded(INVALID_MESSAGES, detail) ?? tr("That request isn't valid.", "La solicitud no es válida.");
    case "not_found":
      return worded(NOT_FOUND_MESSAGES, detail) ?? tr("It no longer exists.", "Ya no existe.");
    case "blocked_attachment":
      return worded(BLOCKED_MESSAGES, detail) ?? tr("This attachment was blocked for your safety.", "Este adjunto se bloqueó por tu seguridad.");
    case "too_large":
      return tr("This is too large to open.", "Es demasiado grande para abrirlo.");
    case "refused":
      return worded(REFUSED_MESSAGES, detail) ?? tr("The server refused the request.", "El servidor rechazó la solicitud.");
    case "host_paused":
      return tr(`Mindy paused connections to ${detail ?? "the server"} so it doesn't get blocked. Try again later.`, `Mindy pausó las conexiones a ${detail ?? "el servidor"} para que no lo bloqueen. Inténtalo más tarde.`);
    case "host_unresponsive":
      return tr("The server isn't responding. Your IP may be blocked by the host's firewall.", "El servidor no responde. Puede que tu IP esté bloqueada por el firewall del hosting.");
    case "storage":
      return tr("Mindy couldn't save your data on this device.", "Mindy no pudo guardar tus datos en este dispositivo.");
    case "update_failed":
      return detail === "install"
        ? tr("The update could not be installed.", "No se pudo instalar la actualización.")
        : tr("Could not check for updates.", "No se pudo buscar actualizaciones.");
    default:
      return tr("Something went wrong.", "Algo salió mal.");
  }
}
