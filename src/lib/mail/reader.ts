// The reader: opening a message, the body cache and the reader-side actions. The cache is keyed by
// `refKey(ref)` and every detail carries its ref, so a body can only ever be shown for the very
// message (account, folder, generation, UID) it was fetched for; reader actions use `refOf(detail)`.
import { api } from "../api";
import { errorKind, userMessage } from "../errors";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { OPEN_PROGRESS_BYTES } from "../attachment-open";
import { refKey, refOf, sameRef, type MessageDetail, type MessageRef } from "../types";
import type { MailStore } from "../store.svelte";
import { setFlag } from "./actions";
import { isActionable } from "./rows";

// ---------- Body cache (in memory only; cleared when the app closes) ----------

export function cacheDetail(s: MailStore, detail: MessageDetail) {
  s.detailCache.set(refKey(detail), detail);
}

/** Forgets the cached bodies of these messages. */
export function dropDetails(s: MailStore, refs: MessageRef[]) {
  for (const ref of refs) s.detailCache.delete(refKey(ref));
}

/** Forgets every cached body the predicate selects (a folder gone, an account removed, a role changed). */
export function dropDetailsWhere(s: MailStore, test: (ref: MessageRef, detail: MessageDetail) => boolean) {
  for (const [key, detail] of [...s.detailCache]) if (test(refOf(detail), detail)) s.detailCache.delete(key);
}

/**
 * A body fetched with remote images allowed must not outlive its folder becoming Junk
 * (a changed mapping or a refreshed list): drop it, and refetch it if it is the open one.
 */
export function dropJunkImageDetails(s: MailStore, accountId: string) {
  const openedRef = s.detail ? refOf(s.detail) : undefined;
  let reopen = false;
  dropDetailsWhere(s, (ref, detail) => {
    const drop = ref.accountId === accountId && detail.remoteImages === "shown" && s.folderRole(ref.accountId, ref.folder) === "junk";
    if (drop && sameRef(ref, openedRef)) reopen = true;
    return drop;
  });
  if (reopen && s.openKey !== null) {
    s.detail = null;
    void open(s, s.openKey);
  }
}

// ---------- Opening ----------

export function closeReader(s: MailStore) {
  clearTimeout(s.readTimer);
  s.detailToken++;
  s.openKey = null;
  s.openRef = null;
  s.detail = null;
  s.detailError = null;
  s.detailLoading = false;
}

/** Opens a message; `key` is its row id. Display-only rows (no generation, or header-index) are never opened. */
export async function open(s: MailStore, key: string) {
  if (s.compose && s.composeInline) {
    // An inline reply belongs to the open message: keep it, or save it before moving on.
    if (key === s.openKey) return;
    if (s.inlineCloser && !(await s.inlineCloser())) return;
  }
  const summary = s.find(key);
  if (!isActionable(summary)) return;
  const ref = summary.ref;
  if (s.folderRole(ref.accountId, ref.folder) === "drafts") {
    s.cursorKey = key;
    await s.resumeDraft(ref);
    return;
  }
  s.cursorKey = key;
  s.openKey = key;
  s.openRef = ref;
  if (!s.folders[ref.accountId] && !s.foldersLoading[ref.accountId]) void s.loadFolders(ref.accountId);
  s.detailError = null;
  const token = ++s.detailToken;
  clearTimeout(s.readTimer); // another message opened: its pending "mark as read" is cancelled
  const wasUnread = !summary.seen;
  // With "after N seconds" or "manually" the message stays unread for now.
  const defer = wasUnread && s.reading.mode !== "open";
  const setSeenLocal = (seen: boolean) => {
    const m = s.find(key);
    if (m) m.seen = seen;
  };
  if (!defer) setSeenLocal(true); // optimistic: get_message marks read

  let cached = s.detailCache.get(refKey(ref));
  // Never serve a body fetched with images allowed for a folder that is Junk now.
  if (cached && cached.remoteImages === "shown" && s.folderRole(ref.accountId, ref.folder) === "junk") {
    s.detailCache.delete(refKey(ref));
    cached = undefined;
  }
  if (cached) {
    s.detail = cached;
    s.detailLoading = false;
    // Opening again must still mark it read on the server if it was marked unread meanwhile.
    if (defer) scheduleRead(s, key);
    else if (wasUnread) {
      api.setFlag([ref], "seen", true).then(
        () => void s.refreshStatus(ref.accountId, [ref.folder]),
        (e) => {
          setSeenLocal(false);
          toasts.error(tr(`Could not mark as read: ${userMessage(e)}`, `No se pudo marcar como leído: ${userMessage(e)}`));
        },
      );
    }
    return;
  }

  s.detail = null;
  s.detailLoading = true;
  try {
    const detail = await api.getMessage(ref, false);
    // The reader only ever shows the message that was asked for.
    if (!sameRef(refOf(detail), ref)) {
      if (token === s.detailToken) staleDetail(s);
      return;
    }
    s.rememberRecipients(ref.accountId, [detail]);
    cacheDetail(s, detail);
    const listed = s.find(key);
    if (listed) listed.hasAttachments = detail.attachments.length > 0;
    // get_message reads with BODY[] and so marks the message seen on the server: undo that when deferring.
    const reverted = defer ? keepUnread(s, key, ref) : null;
    if (token !== s.detailToken) return;
    s.detail = detail;
    if (reverted) void reverted.then((ok) => { if (ok && s.openKey === key && token === s.detailToken) scheduleRead(s, key); });
    else if (wasUnread) void s.refreshStatus(ref.accountId, [ref.folder]);
  } catch (e) {
    if (wasUnread) setSeenLocal(false);
    if (token !== s.detailToken) return;
    if (errorKind(e) === "stale_folder") {
      staleDetail(s);
      return;
    }
    s.detailError = userMessage(e);
  } finally {
    if (token === s.detailToken) s.detailLoading = false;
  }
}

/**
 * Opens a message known only by its ref (a notification click or toast): it must be in the list on
 * screen under the same generation. Resolves true when it is open.
 */
export async function openRef(s: MailStore, ref: MessageRef): Promise<boolean> {
  const key = refKey(ref);
  if (!isActionable(s.find(key))) return false;
  await open(s, key);
  return s.openKey === key;
}

/** The server says the open message's folder changed generation: show nothing of it and refresh the list. */
function staleDetail(s: MailStore) {
  closeReader(s);
  toasts.error(tr("The message changed on the server; the list was refreshed.", "El mensaje cambió en el servidor; la lista se actualizó."));
  void s.refresh();
}

/** Puts the unread flag back after get_message read the message; false when the server refused. */
async function keepUnread(s: MailStore, key: string, ref: MessageRef): Promise<boolean> {
  try {
    await api.setFlag([ref], "seen", false);
    void s.refreshStatus(ref.accountId, [ref.folder]);
    return true;
  } catch (e) {
    const m = s.find(key);
    if (m) m.seen = true; // the server did mark it read
    toasts.error(tr(`Could not keep the message unread: ${userMessage(e)}`, `No se pudo mantener el mensaje como no leído: ${userMessage(e)}`));
    return false;
  }
}

/** In "after N seconds" mode, marks the open message read once it has stayed open. */
function scheduleRead(s: MailStore, key: string) {
  clearTimeout(s.readTimer);
  if (s.reading.mode !== "delay") return;
  s.readTimer = setTimeout(() => {
    const m = s.find(key);
    if (s.openKey === key && m && !m.seen) void setFlag(s, [key], "seen", true);
  }, s.reading.seconds * 1000);
}

/** Re-fetches the open message with remote images shown (this message only). */
export async function showRemoteImages(s: MailStore) {
  const ref = s.detail ? refOf(s.detail) : undefined;
  if (!ref) return;
  const token = ++s.detailToken;
  try {
    const detail = await api.getMessage(ref, true);
    // Only the same message may be cached or shown.
    if (!sameRef(refOf(detail), ref)) return;
    cacheDetail(s, detail);
    if (token === s.detailToken && sameRef(s.openRef, ref)) s.detail = detail;
  } catch (e) {
    if (errorKind(e) === "stale_folder" && token === s.detailToken) {
      staleDetail(s);
      return;
    }
    toasts.error(tr(`Could not load images: ${userMessage(e)}`, `No se pudieron cargar las imágenes: ${userMessage(e)}`));
  }
}

// ---------- Trusted senders ----------

export async function loadTrustedSenders(s: MailStore) {
  try {
    s.trustedSenders = await api.listTrustedSenders();
  } catch (e) {
    toasts.error(tr(`Could not load trusted senders: ${userMessage(e)}`, `No se pudieron cargar los remitentes de confianza: ${userMessage(e)}`));
  }
}

/** Always show images from this sender, then reload the open message. */
export async function trustSender(s: MailStore, email: string) {
  if (!s.detail) return;
  try {
    await api.trustSender(email);
  } catch (e) {
    toasts.error(tr(`Could not trust sender: ${userMessage(e)}`, `No se pudo agregar el remitente de confianza: ${userMessage(e)}`));
    return;
  }
  s.detailCache.clear(); // cached messages from this sender were fetched with images blocked
  await loadTrustedSenders(s);
  await showRemoteImages(s);
  toasts.success(tr(`Images from ${email} will be shown`, `Se mostrarán las imágenes de ${email}`));
}

/** Removes the senders in ONE backend call (all or none), then forgets the bodies fetched under their trust. */
export async function untrustSenders(s: MailStore, emails: string[]) {
  if (!emails.length) return;
  try {
    await api.untrustSenders(emails);
  } catch (e) {
    toasts.error(tr(`Could not remove the senders: ${userMessage(e)}`, `No se pudieron quitar los remitentes: ${userMessage(e)}`));
    return;
  }
  s.detailCache.clear();
  await loadTrustedSenders(s);
}

// ---------- Attachments (by the open message's ref) ----------

export async function saveAttachment(s: MailStore, ref: MessageRef, index: number) {
  try {
    const path = await api.saveAttachment(ref, index);
    if (path) toasts.success(tr(`Saved to ${path}`, `Guardado en ${path}`));
  } catch (e) {
    toasts.error(tr(`Could not save attachment: ${userMessage(e)}`, `No se pudo guardar el archivo adjunto: ${userMessage(e)}`));
  }
}

/** Opens an attachment with the system default app (via a Mindy temp file). */
export async function openAttachment(s: MailStore, ref: MessageRef, index: number, size = 0) {
  const progress = size >= OPEN_PROGRESS_BYTES ? toasts.show("info", tr("Preparing attachment…", "Preparando el archivo adjunto…"), 60000) : null;
  try {
    await api.openAttachment(ref, index);
  } catch (e) {
    toasts.error(tr(`Could not open attachment: ${userMessage(e)}`, `No se pudo abrir el archivo adjunto: ${userMessage(e)}`));
  } finally {
    if (progress !== null) toasts.dismiss(progress);
  }
}
