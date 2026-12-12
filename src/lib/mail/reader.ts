// The reader flow: opening a message, loading its body and the reader-side actions. The state and the body
// cache live in stores/reader.svelte.ts (keyed by `refKey(ref)`; every detail carries its ref, so a body can only
// be shown for the very message it was fetched for). Reader actions use `refOf(detail)`.
import { api } from "../api";
import { errorKind, userMessage } from "../errors";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { OPEN_PROGRESS_BYTES } from "../attachment-open";
import { refKey, refOf, sameRef, type DraftRef, type Folder, type MessageRef } from "../types";
import type { AccountsStore } from "../stores/accounts.svelte";
import type { ComposeStore } from "../stores/compose.svelte";
import type { ListStore } from "../stores/list.svelte";
import type { PrefsStore } from "../stores/prefs.svelte";
import type { ReaderStore } from "../stores/reader.svelte";
import type { SelectionStore } from "../stores/selection.svelte";
import { isActionable } from "./rows";
import type { Addressed } from "./accounts";

/** What the reader flow reads and writes: the open message and its body, the list, and the account and draft flows it uses. */
export interface ReaderContext {
  readonly accounts: AccountsStore;
  readonly composer: ComposeStore;
  readonly list: ListStore;
  readonly prefs: PrefsStore;
  readonly reader: ReaderStore;
  readonly selection: SelectionStore;
  folderRole(accountId: string, folder: string): string | null;
  loadFolders(accountId: string): Promise<Folder[]>;
  refresh(): Promise<void>;
  refreshStatus(accountId: string, paths?: string[]): Promise<void>;
  rememberRecipients(accountId: string, messages: Addressed[]): void;
  resumeDraft(draft: DraftRef): Promise<void>;
  setSeen(keys: string[], seen: boolean): Promise<void>;
}

/**
 * A body fetched with remote images allowed must not outlive its folder becoming Junk
 * (a changed mapping or a refreshed list): drop it, and refetch it if it is the open one.
 */
export function dropJunkImageDetails(s: ReaderContext, accountId: string) {
  const openedRef = s.reader.detail ? refOf(s.reader.detail) : undefined;
  let reopen = false;
  s.reader.dropDetailsWhere((ref, detail) => {
    const drop = ref.accountId === accountId && detail.remoteImages === "shown" && s.folderRole(ref.accountId, ref.folder) === "junk";
    if (drop && sameRef(ref, openedRef)) reopen = true;
    return drop;
  });
  if (reopen && s.reader.openKey !== null) {
    s.reader.detail = null;
    void open(s, s.reader.openKey);
  }
}

/** Opens a message; `key` is its row id. Display-only rows (no generation, or header-index) are never opened. */
export async function open(s: ReaderContext, key: string) {
  if (s.composer.inlineOpen) {
    // An inline reply belongs to the open message: keep it, or save it before moving on.
    if (key === s.reader.openKey) return;
    if (!(await s.composer.closeInline())) return;
  }
  const summary = s.list.find(key);
  if (!isActionable(summary)) return;
  const ref = summary.ref;
  if (s.folderRole(ref.accountId, ref.folder) === "drafts") {
    s.selection.cursorKey = key;
    await s.resumeDraft(ref);
    return;
  }
  s.selection.cursorKey = key;
  s.reader.openKey = key;
  s.reader.openRef = ref;
  if (!s.accounts.folders[ref.accountId] && !s.accounts.foldersLoading[ref.accountId]) void s.loadFolders(ref.accountId);
  s.reader.detailError = null;
  const token = ++s.reader.detailToken;
  clearTimeout(s.reader.readTimer); // another message opened: its pending "mark as read" is cancelled
  const wasUnread = !summary.seen;
  // With "after N seconds" or "manually" the message stays unread for now.
  const defer = wasUnread && s.prefs.reading.mode !== "open";
  const setSeenLocal = (seen: boolean) => {
    const m = s.list.find(key);
    if (m) m.seen = seen;
  };
  if (!defer) setSeenLocal(true); // optimistic: get_message marks read

  let cached = s.reader.detailCache.get(refKey(ref));
  // Never serve a body fetched with images allowed for a folder that is Junk now.
  if (cached && cached.remoteImages === "shown" && s.folderRole(ref.accountId, ref.folder) === "junk") {
    s.reader.detailCache.delete(refKey(ref));
    cached = undefined;
  }
  if (cached) {
    s.reader.detail = cached;
    s.reader.detailLoading = false;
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

  s.reader.detail = null;
  s.reader.detailLoading = true;
  try {
    const detail = await api.getMessage(ref, false);
    // The reader only ever shows the message that was asked for.
    if (!sameRef(refOf(detail), ref)) {
      if (token === s.reader.detailToken) staleDetail(s);
      return;
    }
    s.rememberRecipients(ref.accountId, [detail]);
    s.reader.cacheDetail(detail);
    const listed = s.list.find(key);
    if (listed) listed.hasAttachments = detail.attachments.length > 0;
    // get_message reads with BODY[] and so marks the message seen on the server: undo that when deferring.
    const reverted = defer ? keepUnread(s, key, ref) : null;
    if (token !== s.reader.detailToken) return;
    s.reader.detail = detail;
    if (reverted) void reverted.then((ok) => { if (ok && s.reader.openKey === key && token === s.reader.detailToken) scheduleRead(s, key); });
    else if (wasUnread) void s.refreshStatus(ref.accountId, [ref.folder]);
  } catch (e) {
    if (wasUnread) setSeenLocal(false);
    if (token !== s.reader.detailToken) return;
    if (errorKind(e) === "stale_folder") {
      staleDetail(s);
      return;
    }
    s.reader.detailError = userMessage(e);
  } finally {
    if (token === s.reader.detailToken) s.reader.detailLoading = false;
  }
}

/**
 * Opens a message known only by its ref (a notification click or toast): it must be in the list on
 * screen under the same generation. Resolves true when it is open.
 */
export async function openRef(s: ReaderContext, ref: MessageRef): Promise<boolean> {
  const key = refKey(ref);
  if (!isActionable(s.list.find(key))) return false;
  await open(s, key);
  return s.reader.openKey === key;
}

/** The server says the open message's folder changed generation: show nothing of it and refresh the list. */
function staleDetail(s: ReaderContext) {
  s.reader.close();
  toasts.error(tr("The message changed on the server; the list was refreshed.", "El mensaje cambió en el servidor; la lista se actualizó."));
  void s.refresh();
}

/** Puts the unread flag back after get_message read the message; false when the server refused. */
async function keepUnread(s: ReaderContext, key: string, ref: MessageRef): Promise<boolean> {
  try {
    await api.setFlag([ref], "seen", false);
    void s.refreshStatus(ref.accountId, [ref.folder]);
    return true;
  } catch (e) {
    const m = s.list.find(key);
    if (m) m.seen = true; // the server did mark it read
    toasts.error(tr(`Could not keep the message unread: ${userMessage(e)}`, `No se pudo mantener el mensaje como no leído: ${userMessage(e)}`));
    return false;
  }
}

/** In "after N seconds" mode, marks the open message read once it has stayed open. */
function scheduleRead(s: ReaderContext, key: string) {
  clearTimeout(s.reader.readTimer);
  if (s.prefs.reading.mode !== "delay") return;
  s.reader.readTimer = setTimeout(() => {
    const m = s.list.find(key);
    if (s.reader.openKey === key && m && !m.seen) void s.setSeen([key], true);
  }, s.prefs.reading.seconds * 1000);
}

/** Re-fetches the open message with remote images shown (this message only). */
export async function showRemoteImages(s: ReaderContext) {
  const ref = s.reader.detail ? refOf(s.reader.detail) : undefined;
  if (!ref) return;
  const token = ++s.reader.detailToken;
  try {
    const detail = await api.getMessage(ref, true);
    // Only the same message may be cached or shown.
    if (!sameRef(refOf(detail), ref)) return;
    s.reader.cacheDetail(detail);
    if (token === s.reader.detailToken && sameRef(s.reader.openRef, ref)) s.reader.detail = detail;
  } catch (e) {
    if (errorKind(e) === "stale_folder" && token === s.reader.detailToken) {
      staleDetail(s);
      return;
    }
    toasts.error(tr(`Could not load images: ${userMessage(e)}`, `No se pudieron cargar las imágenes: ${userMessage(e)}`));
  }
}

// ---------- Trusted senders ----------

export async function loadTrustedSenders(s: ReaderContext) {
  try {
    s.reader.trustedSenders = await api.listTrustedSenders();
  } catch (e) {
    toasts.error(tr(`Could not load trusted senders: ${userMessage(e)}`, `No se pudieron cargar los remitentes de confianza: ${userMessage(e)}`));
  }
}

/** Always show images from this sender, then reload the open message. */
export async function trustSender(s: ReaderContext, email: string) {
  if (!s.reader.detail) return;
  try {
    await api.trustSender(email);
  } catch (e) {
    toasts.error(tr(`Could not trust sender: ${userMessage(e)}`, `No se pudo agregar el remitente de confianza: ${userMessage(e)}`));
    return;
  }
  s.reader.clearCache(); // cached messages from this sender were fetched with images blocked
  await loadTrustedSenders(s);
  await showRemoteImages(s);
  toasts.success(tr(`Images from ${email} will be shown`, `Se mostrarán las imágenes de ${email}`));
}

/** Removes the senders in ONE backend call (all or none), then forgets the bodies fetched under their trust. */
export async function untrustSenders(s: ReaderContext, emails: string[]) {
  if (!emails.length) return;
  try {
    await api.untrustSenders(emails);
  } catch (e) {
    toasts.error(tr(`Could not remove the senders: ${userMessage(e)}`, `No se pudieron quitar los remitentes: ${userMessage(e)}`));
    return;
  }
  s.reader.clearCache();
  await loadTrustedSenders(s);
}

// ---------- Attachments (by the open message's ref) ----------

export async function saveAttachment(s: ReaderContext, ref: MessageRef, index: number) {
  try {
    const path = await api.saveAttachment(ref, index);
    if (path) toasts.success(tr(`Saved to ${path}`, `Guardado en ${path}`));
  } catch (e) {
    toasts.error(tr(`Could not save attachment: ${userMessage(e)}`, `No se pudo guardar el archivo adjunto: ${userMessage(e)}`));
  }
}

/** Opens an attachment with the system default app (via a Mindy temp file). */
export async function openAttachment(s: ReaderContext, ref: MessageRef, index: number, size = 0) {
  const progress = size >= OPEN_PROGRESS_BYTES ? toasts.show("info", tr("Preparing attachment…", "Preparando el archivo adjunto…"), 60000) : null;
  try {
    await api.openAttachment(ref, index);
  } catch (e) {
    toasts.error(tr(`Could not open attachment: ${userMessage(e)}`, `No se pudo abrir el archivo adjunto: ${userMessage(e)}`));
  } finally {
    if (progress !== null) toasts.dismiss(progress);
  }
}
