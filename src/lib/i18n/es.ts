// Latin American Spanish (es-419) message catalogue — strictly tú register, no voseo.
import type { Catalogue } from "./en";

export const es = {
  // Common
  "common.undo": "Deshacer",

  // Dates
  "date.today": "Hoy",
  "date.yesterday": "Ayer",
  "date.week": "Esta semana",
  "date.month": "Este mes",
  "date.none": "Sin fecha",

  // Folder roles
  "folder.role.inbox": "Bandeja de entrada",
  "folder.role.drafts": "Borradores",
  "folder.role.sent": "Enviados",
  "folder.role.archive": "Archivo",
  "folder.role.all": "Todos los correos",
  "folder.role.spam": "Correo no deseado",
  "folder.role.junk": "Correo no deseado",
  "folder.role.trash": "Papelera",

  // Unified views
  "unified.title.unseen": "No leídos",
  "unified.title.flagged": "Destacados",
  "unified.title.search": "Resultados de búsqueda",
  "unified.title.all": "Todas las bandejas de entrada",

  // Themes
  "theme.light": "Claro",
  "theme.dark": "Oscuro",
  "theme.brisa": "Brisa",
  "theme.aire": "Aire",
  "theme.cristal": "Cristal",
  "theme.system": "Sistema",

  // Check intervals
  "checkInterval.auto": "Automático (instantáneo)",
  "checkInterval.1": "Cada 1 min",
  "checkInterval.3": "Cada 3 min",
  "checkInterval.5": "Cada 5 min",
  "checkInterval.10": "Cada 10 min",

  // Accounts settings
  "account.error.displayName": "Ingresa un nombre.",
  "account.error.username": "Ingresa el nombre de usuario.",
  "account.error.imapHost": "Ingresa el servidor IMAP.",
  "account.error.smtpHost": "Ingresa el servidor SMTP.",
  "account.error.port": "El puerto debe estar entre 1 y 65535.",
  "account.error.passwordAgain": "Ingresa de nuevo la contraseña para usar otro servidor.",
  "account.provider.google": "Google · inicio de sesión con Google",
  "account.provider.microsoft": "Microsoft · inicio de sesión con Microsoft",

  // Sending & undo
  "send.quitWait": "Hay un correo saliendo. Aguarda 5 segundos e intenta salir de nuevo.",
  "send.pending": "Este mensaje se está enviando.",
  "send.failedReopened": "No se pudo enviar el mensaje: {reason}. Se abrió de nuevo para que lo envíes o lo guardes.",
  "send.undoCountdown": "Enviando en {seconds} s",

  // Compose & formatting
  "compose.uncertainDelivery": "Es posible que el envío se haya completado. Revisa Enviados antes de volver a intentarlo.",
  "compose.title.new": "Nuevo mensaje",
  "compose.title.reply": "Responder",
  "compose.title.replyAll": "Responder a todos",
  "compose.title.forward": "Reenviar",
  "compose.draft.imagesBlocked": "Las imágenes remotas de este borrador están ocultas. Muéstralas o quítalas para guardar.",
  "compose.draft.noUidplusKept": "Este servidor no admite UIDPLUS, así que las copias anteriores del borrador se conservan en Borradores.",
  "compose.draft.discardKept": "El borrador guardado se conservó en Borradores: el servidor no admite UIDPLUS o la carpeta cambió.",
  "compose.draft.deleteFailed": "No se pudo eliminar el borrador: {reason}",
  "compose.error.recipientRequired": "Agrega al menos un destinatario.",
  "compose.error.invalidAddresses": {
    one: "Revisa esta dirección: {addresses}",
    other: "Revisa estas direcciones: {addresses}",
  },
  "compose.error.toRequired": "Agrega al menos un destinatario en Para.",
  "compose.error.attachmentsOverLimit": "Los archivos adjuntos suman {size}; el límite es 25 MB.",
  "compose.error.attachmentsReadback": "No se pudieron leer los adjuntos del borrador guardado. El mensaje no se envió.",
  "compose.quote.someone": "alguien",
  "compose.quote.headerWithDate": "El {when}, {sender} escribió:",
  "compose.quote.header": "{sender} escribió:",
  "compose.forward.from": "De",
  "compose.forward.date": "Fecha",
  "compose.forward.subject": "Asunto",
  "compose.forward.to": "Para",
  "compose.forward.banner": "Mensaje reenviado",

  // Message actions
  "message.noSubject": "(sin asunto)",

  // Delete confirmations & summaries
  "delete.confirm.title": "¿Eliminar definitivamente?",
  "delete.confirm.message": {
    one: "Eliminar definitivamente {count} correo. No se puede deshacer.",
    other: "Eliminar definitivamente {count} correos. No se puede deshacer.",
  },
  "delete.confirm.alsoMoved": {
    one: "El otro se moverá a la papelera.",
    other: "Los otros {count} se moverán a la papelera.",
  },
  "delete.confirm.button": "Eliminar {count}",
  "delete.toast.deleted": {
    one: "Mensaje eliminado permanentemente",
    other: "{count} mensajes eliminados permanentemente",
  },
  "delete.toast.trashed": {
    one: "Movido a la papelera",
    other: "{count} mensajes movidos a la papelera",
  },
  "delete.summary.deleted": "{count} mensajes eliminados permanentemente",
  "delete.summary.trashed": "{count} mensajes movidos a la papelera",
  "delete.summary.withFailed": "{base}; {failed} no se pudieron eliminar",
  "delete.summary.mixed": "{trashed} mensajes movidos a la papelera; {permanent} eliminados permanentemente",

  // Drag & cross-account move
  "drag.badge": {
    one: "Mover {count} correo",
    other: "Mover {count} correos",
  },
  "crossMove.moved": {
    one: "1 mensaje movido a {target}",
    other: "{count} mensajes movidos a {target}",
  },
  "crossMove.copiedOnly": "{count} solo copiados, se conservaron los originales{why}",
  "crossMove.markedDeleted": "{count} copiados, pero el servidor no eliminó el original (quedó marcado como eliminado)",
  "crossMove.removalUnconfirmed": "{count} copiados, pero no se pudo confirmar que el original se eliminó (revisa la carpeta de origen)",
  "crossMove.failed": "{count} fallaron{why}",
  "crossMove.progress": "Moviendo mensaje {done} de {total}…",

  // Spam
  "spam.toast.reported": {
    one: "Marcado como spam y movido a no deseado",
    other: "{count} mensajes marcados como spam y movidos a no deseado",
  },
  "spam.toast.notSpam": {
    one: "Marcado como no spam y movido a la bandeja de entrada",
    other: "{count} mensajes marcados como no spam y movidos a la bandeja de entrada",
  },

  // Folder management
  "folder.delete.confirm": "¿Eliminar la carpeta “{folder}” de {account}? Su contenido podría eliminarse permanentemente del servidor. Esta acción no se puede deshacer.",
  "folder.delete.subfolders": "También contiene subcarpetas, que se eliminarán junto con ella.",
  "folder.name.empty": "Escribe un nombre.",
  "folder.name.invalidChars": "El nombre contiene caracteres no permitidos.",
  "folder.name.containsDelimiter": "El nombre no puede contener «{delimiter}».",
  "folder.empty.allMessages": "todos los mensajes",
  "folder.empty.messageCount": {
    one: "{count} mensaje",
    other: "{count} mensajes",
  },
  "folder.empty.confirm": "¿Eliminar permanentemente {target} de «{folder}» en {account}? Esta acción no se puede deshacer.",

  // Special folders
  "specialFolder.question.trash": "No encontramos la Papelera de {email}. Elige cuál es.",
  "specialFolder.question.junk": "No encontramos la carpeta de Correo no deseado de {email}. Elige cuál es.",
  "specialFolder.question.drafts": "No encontramos la carpeta de Borradores de {email}. Elige cuál es.",
  "specialFolder.question.sent": "No encontramos la carpeta de Enviados de {email}. Elige cuál es.",
  "specialFolder.question.archive": "No encontramos la carpeta de Archivo de {email}. Elige cuál es.",
  "specialFolder.cancelled": "Cancelado: no se eligió la carpeta de {role}.",
  "specialFolder.duplicate": "«{path}» no puede usarse para más de una función ({roles}). Elige una carpeta distinta para cada una.",

  // Rules
  "rules.field.from": "remitente",
  "rules.field.to": "destinatario",
  "rules.field.subject": "asunto",
  "rules.field.fromAddress": "dirección del remitente",
  "rules.field.toAddress": "dirección del destinatario",
  "rules.op.equals": "es",
  "rules.op.contains": "contiene",
  "rules.action.move": "mover a {folder}",
  "rules.action.markRead": "marcar como leído",
  "rules.action.flag": "destacar",
  "rules.action.junk": "marcar como no deseado",
  "rules.joiner.all": " y ",
  "rules.joiner.any": " o ",
  "rules.describe": "Si {conditions}: {actions}",
  "rules.applied.none": "Ningún mensaje existente coincide con esta regla.",
  "rules.applied.summary": {
    one: "Regla aplicada a {count} mensaje existente ({moved} movidos).",
    other: "Regla aplicada a {count} mensajes existentes ({moved} movidos).",
  },
  "rules.applied.markedDeleted": " {count} copiados pero aún marcados como eliminados en la Bandeja de entrada.",
  "rules.applied.errors": " Algunas acciones fallaron: {reason}",

  // Mail flows: accounts
  "mail.account.added": "Se agregó {email}",
  "mail.account.removeFailed": "No se pudo eliminar la cuenta: {reason}",
  "mail.account.indexDeleteFailed": "La cuenta se eliminó, pero no se pudo borrar su índice local de cabeceras; se reintentará al iniciar.",
  "mail.account.removed": "Se eliminó {email}",

  // Mail flows: actions
  "mail.actions.syncFailed": "No se pudo sincronizar la carpeta, así que no se cambió nada. Inténtalo de nuevo con conexión.",
  "mail.actions.listChanged": "La lista cambió antes de ejecutar esto, así que no se cambió nada.",
  "mail.actions.markReadFailed": "No se pudo marcar como leído: {reason}",
  "mail.actions.markUnreadFailed": "No se pudo marcar como no leído: {reason}",
  "mail.actions.flagFailed": "No se pudo destacar mensajes: {reason}",
  "mail.actions.unflagFailed": "No se pudo quitar el destacado de los mensajes: {reason}",
  "mail.actions.deleteFailed": "No se pudieron eliminar los mensajes en {folder} ({accountId}): {reason}",
  "mail.actions.deleteCancelled": "No se eliminó nada: no se eligió la Papelera.",
  "mail.actions.spamCancelled": "No se movió nada: no se eligió la carpeta de correo no deseado.",
  "mail.actions.updateFailed": "No se pudieron actualizar los mensajes en {folder} ({accountId}): {reason}",
  "mail.actions.foldersLoadFailed": "No se pudieron cargar las carpetas de la cuenta {accountId}: {reason}. Intenta cargar las carpetas nuevamente.",
  "mail.actions.noArchiveFolder": "La cuenta {accountId} no tiene una carpeta de archivo anunciada. Configúrala en el servidor y actualiza las carpetas.",
  "mail.actions.noJunkFolder": "La cuenta {accountId} no tiene una carpeta de correo no deseado anunciada. Configúrala en el servidor y actualiza las carpetas.",
  "mail.actions.invalidDestination": "Selecciona mensajes y una carpeta de destino válida.",
  "mail.actions.listChangedRefresh": "La lista cambió; actualiza e inténtalo de nuevo.",
  "mail.actions.moveFailed": "No se pudieron mover los mensajes en {folder} ({accountId}): {reason}",
  "mail.actions.movedTo": "Movido a {folder}",

  // Mail flows: compose
  "mail.compose.unsentQueued": "Un mensaje que no se envió se abrirá cuando cierres este.",
  "mail.compose.closeBeforeDraft": "Cierra el mensaje que estás redactando antes de abrir un borrador.",
  "mail.compose.openDraftFailed": "No se pudo abrir el borrador: {reason}",
  "mail.compose.sent": "Mensaje enviado",
  "mail.compose.sentNotAnswered": "Enviado, pero no se pudo marcar el mensaje original como respondido.",

  // Mail flows: list
  "mail.list.loadMoreFailed": "No se pudieron cargar más mensajes: {reason}",

  // Mail flows: preferences
  "mail.prefs.soundFailed": "No se pudo cambiar el sonido de las notificaciones: {reason}",
  "mail.prefs.notificationsFailed": "No se pudieron cambiar las notificaciones: {reason}",
  "mail.prefs.checkIntervalFailed": "No se pudo cambiar cada cuánto se busca correo: {reason}",
  "mail.prefs.toastDeleteFailed": "No se pudo eliminar el mensaje desde la notificación: {reason}",
  "mail.prefs.toastFlagFailed": "No se pudo destacar el mensaje desde la notificación: {reason}",
  "mail.prefs.toastReplyFailed": "No se pudo responder al mensaje desde la notificación: {reason}",

  // Mail flows: reader
  "mail.reader.staleDetail": "El mensaje cambió en el servidor; la lista se actualizó.",
  "mail.reader.keepUnreadFailed": "No se pudo mantener el mensaje como no leído: {reason}",
  "mail.reader.loadImagesFailed": "No se pudieron cargar las imágenes: {reason}",
  "mail.reader.loadTrustedFailed": "No se pudieron cargar los remitentes de confianza: {reason}",
  "mail.reader.trustFailed": "No se pudo agregar el remitente de confianza: {reason}",
  "mail.reader.trusted": "Se mostrarán las imágenes de {email}",
  "mail.reader.untrustFailed": "No se pudieron quitar los remitentes: {reason}",
  "mail.reader.attachmentSaved": "Guardado en {path}",
  "mail.reader.attachmentSaveFailed": "No se pudo guardar el archivo adjunto: {reason}",
  "mail.reader.attachmentPreparing": "Preparando el archivo adjunto…",
  "mail.reader.attachmentOpenFailed": "No se pudo abrir el archivo adjunto: {reason}",

  // Mail flows: signatures
  "mail.signatures.loadFailed": "No se pudieron cargar las firmas: {reason}",
  "mail.signatures.deleteFailed": "No se pudo eliminar la firma: {reason}",
  "mail.signatures.deleted": "Se eliminó “{name}”",

  // Errors: invalid detail codes
  "error.invalid.account_exists": "Esa cuenta ya está agregada.",
  "error.invalid.account_changed": "Esta cuenta cambió mientras tanto. Revísala y guarda de nuevo.",
  "error.invalid.account_order": "El nuevo orden de cuentas no es válido. Actualiza e inténtalo de nuevo.",
  "error.invalid.display_name_required": "Escribe un nombre para mostrar.",
  "error.invalid.email_invalid": "Escribe una dirección de correo válida.",
  "error.invalid.password_required": "Escribe la contraseña.",
  "error.invalid.password_again": "Escribe la contraseña de nuevo para usar otro servidor.",
  "error.invalid.google_sign_in": "Las cuentas de Google inician sesión con Google.",
  "error.invalid.microsoft_sign_in": "Las cuentas de Microsoft inician sesión con Microsoft.",
  "error.invalid.username_required": "Escribe el nombre de usuario.",
  "error.invalid.server_host_required": "Escribe el servidor.",
  "error.invalid.server_port_required": "Escribe el puerto del servidor.",
  "error.invalid.special_folder_duplicate": "Cada carpeta especial necesita una carpeta distinta.",
  "error.invalid.special_folder_unknown": "Esa carpeta no existe en esta cuenta.",
  "error.invalid.special_folder_contested": "Esta carpeta está asignada a más de un rol especial. Corrige primero las carpetas especiales.",
  "error.invalid.folder_invalid": "Ese nombre de carpeta no es válido.",
  "error.invalid.folder_protected": "Esa carpeta está protegida o no existe.",
  "error.invalid.folder_exists": "Ya existe una carpeta con ese nombre.",
  "error.invalid.folder_server": "Este servidor no admite ese cambio de carpeta.",
  "error.invalid.folder_into_itself": "Una carpeta no se puede mover dentro de sí misma.",
  "error.invalid.folder_same": "Elige una carpeta distinta.",
  "error.invalid.messages_one_folder": "Elige mensajes de una sola carpeta.",
  "error.invalid.rule_account": "Una regla necesita una cuenta.",
  "error.invalid.rule_name": "Ponle un nombre a la regla (hasta 100 caracteres).",
  "error.invalid.rule_conditions": "Una regla necesita entre 1 y 10 condiciones.",
  "error.invalid.rule_condition_value": "Cada condición necesita un valor (hasta 256 caracteres).",
  "error.invalid.rule_actions": "Una regla necesita entre 1 y 10 acciones.",
  "error.invalid.rule_move_folder": "Elige la carpeta de destino.",
  "error.invalid.rule_limit": "Esta cuenta tiene demasiadas reglas.",
  "error.invalid.rule_order": "El nuevo orden de reglas no es válido. Actualiza e inténtalo de nuevo.",
  "error.invalid.identity_name": "Ese nombre de remitente no es válido.",
  "error.invalid.identity_address": "Esa dirección de remitente no es válida.",
  "error.invalid.identity_reply_to": "Esa dirección de respuesta no es válida.",
  "error.invalid.search_empty": "Escribe algo para buscar o elige un filtro.",
  "error.invalid.search_date": "El filtro de fecha debe verse así: 2025-07-01.",
  "error.invalid.attachments_too_big": "Los adjuntos son demasiado grandes para enviarlos.",
  "error.invalid.signature_too_big": "La firma es demasiado grande.",
  "error.invalid.check_minutes": "Elige 1, 3, 5 o 10 minutos.",
  "error.invalid.rule_not_found": "Esa regla ya no existe.",
  "error.invalid.identity_not_found": "Esa identidad de remitente ya no existe.",
  "error.invalid.sender_invalid": "La dirección del remitente no es válida.",
  "error.invalid.recipient_invalid": "Uno de los destinatarios no es una dirección válida.",
  "error.invalid.recipient_required": "Agrega al menos un destinatario.",
  "error.invalid.server_name_invalid": "Ese nombre de servidor no es válido.",
  "error.invalid.folder_not_emptyable": "Solo se pueden vaciar Papelera y Correo no deseado.",
  "error.invalid.message_in_trash": "El correo ya está en la Papelera.",
  "error.invalid.attachment_not_found": "Ese adjunto ya no existe.",
  "error.invalid.attachment_unreadable": "No se puede adjuntar ese archivo.",
  "error.invalid.browser_open": "No se pudo abrir el navegador.",
  "error.invalid.draft_foreign_account": "Ese borrador pertenece a otra cuenta; se conservó.",
  "error.invalid.draft_not_in_folder": "Ese mensaje no está en la carpeta Borradores de esta cuenta.",
  "error.invalid.signature_name_required": "Ponle un nombre a la firma.",
  "error.invalid.signature_name_too_long": "El nombre de la firma es demasiado largo.",
  "error.invalid.image_unreadable": "No se puede leer esa imagen.",
  "error.invalid.image_too_big": "Esa imagen es demasiado grande.",
  "error.invalid.image_unsupported": "Usa una imagen PNG, JPEG, GIF o WebP.",
  "error.invalid.save_location": "No se puede guardar en esa ubicación.",
  "error.invalid.open_failed": "No se pudo abrir el archivo.",
  "error.invalid.notification_failed": "No se pudo mostrar la notificación.",
  "error.invalid.signature_not_found": "Esa firma ya no existe.",
  "error.invalid.signature_default_kind": "Ese tipo predeterminado no es válido.",
  "error.invalid.language_unsupported": "Ese idioma no está disponible.",

  // Errors: network details
  "error.network.no_answer": "El servidor no respondió. Revisa el nombre del servidor, el puerto y tu conexión.",
  "error.network.refused": "El servidor rechazó la conexión. Revisa el puerto y la seguridad.",
  "error.network.reset": "Se interrumpió la conexión con el servidor. Inténtalo de nuevo.",
  "error.network.tls": "No se pudo establecer la conexión segura. Revisa la seguridad y el certificado del servidor.",

  // Errors: refused details
  "error.refused.needs_uidplus": "Este servidor no admite UIDPLUS, que Mindy necesita para hacerlo con seguridad.",
  "error.refused.needs_move": "Este servidor no admite mover mensajes entre carpetas.",
  "error.refused.needs_move_or_uidplus": "Este servidor no admite MOVE ni UIDPLUS, así que Mindy no puede mover mensajes con seguridad.",
  "error.refused.needs_special_use": "Este servidor no indica qué carpeta es cada una; elige tú las carpetas especiales.",

  // Errors: not_found details
  "error.notFound.message": "Ese mensaje ya no existe.",
  "error.notFound.identity": "Esa identidad de remitente ya no existe.",

  // Errors: blocked_attachment details
  "error.blocked.antivirus": "Tu antivirus bloqueó este archivo.",
  "error.blocked.policy": "La política de seguridad de Windows bloqueó este archivo.",
  "error.blocked.windows": "Windows bloqueó este archivo.",
  "error.blocked.unverified": "No se pudo verificar el archivo, así que se eliminó.",
  "error.blocked.undeletable": "Bloqueado, y Mindy no pudo eliminarlo. Bórralo manualmente.",
  "error.blocked.dangerous_type": "Este tipo de archivo puede ejecutar código; Mindy no lo abre.",

  // Errors: signature image failures
  "error.image.not_supported_detail": "No se admiten imágenes de tipo {detail}.",
  "error.image.not_supported": "Ese tipo de imagen no se admite.",
  "error.image.content_mismatch": "El archivo no es del tipo de imagen que dice ser.",
  "error.image.unreadable": "No se puede leer la imagen.",
  "error.image.dimensions": "Las dimensiones de la imagen no son válidas.",
  "error.image.optimize_failed": "No se pudo optimizar la imagen.",
  "error.image.malformed": "La dirección de la imagen no es válida.",
  "error.image.timeout": "La imagen tardó demasiado en descargarse.",
  "error.image.network": "No se pudo descargar la imagen.",
  "error.image.refused": "El servidor de la imagen rechazó la descarga.",
  "error.image.too_large": "La imagen es demasiado grande.",
  "error.image.size_limit": "La firma tiene demasiados datos de imágenes.",
  "error.image.tag_too_large": "Una etiqueta de imagen es demasiado grande.",
  "error.image.too_many_images_detail": "La firma tiene demasiadas imágenes ({detail}).",
  "error.image.too_many_images": "La firma tiene demasiadas imágenes.",
  "error.image.httpRemoved": "Las imágenes http:// se quitan al guardar la firma.",

  // Errors: batch qualifiers
  "error.qualifier.not_attempted": "No se intentó porque un paso anterior se detuvo.",
  "error.qualifier.copy_unconfirmed": "Se cortó la conexión mientras se guardaba la copia; puede que exista.",

  // Errors: rule problems
  "error.rule.set_flag": "No se pudieron marcar los correos.",
  "error.rule.no_junk_folder": "Esta cuenta no tiene carpeta de correo no deseado.",
  "error.rule.find_junk_folder": "No se pudo ubicar la carpeta de correo no deseado.",
  "error.rule.move_detail": "No se pudieron mover los correos a «{detail}».",
  "error.rule.move": "No se pudieron mover los correos.",
  "error.rule.marked_deleted_detail": "Los correos se copiaron a «{detail}», pero siguen en la bandeja de entrada marcados como eliminados.",
  "error.rule.marked_deleted": "Los correos se copiaron, pero siguen en la bandeja de entrada marcados como eliminados.",
  "error.rule.read_new": "No se pudieron leer los correos nuevos.",
  "error.rule.no_uid_validity": "El servidor no identificó la carpeta, así que no se cambió nada.",
  "error.rule.unreadable": "No se puede leer esta regla.",
  "error.rule.no_id": "Esta regla no tiene identificador.",
  "error.rule.duplicate_id": "Otra regla tiene el mismo identificador.",

  // Errors: top-level kinds
  "error.stale_folder": "La carpeta cambió en el servidor. Actualiza la lista e inténtalo de nuevo.",
  "error.confirm_permanent_delete": "Esto eliminaría los correos definitivamente. Confirma para continuar.",
  "error.special_folder_missing": "Mindy no sabe cuál es tu carpeta {role}. Elígela en la configuración de la cuenta.",
  "error.timeout": "El servidor tardó demasiado en responder. Inténtalo de nuevo.",
  "error.network": "No se pudo conectar con el servidor. Revisa tu conexión.",
  "error.auth": "No se pudo iniciar sesión. Revisa tus credenciales.",
  "error.invalid": "La solicitud no es válida.",
  "error.not_found": "Ya no existe.",
  "error.blocked_attachment": "Este adjunto se bloqueó por tu seguridad.",
  "error.too_large": "Es demasiado grande para abrirlo.",
  "error.refused": "El servidor rechazó la solicitud.",
  "error.host_paused": "Mindy pausó las conexiones a {host} para que no lo bloqueen. Inténtalo más tarde.",
  "error.host_paused_default_host": "el servidor",
  "error.host_unresponsive": "El servidor no responde. Puede que tu IP esté bloqueada por el firewall del hosting.",
  "error.storage": "Mindy no pudo guardar tus datos en este dispositivo.",
  "error.update_failed.install": "No se pudo instalar la actualización.",
  "error.update_failed.check": "No se pudo buscar actualizaciones.",
  "error.unknown": "Algo salió mal.",
} as const satisfies Catalogue;
