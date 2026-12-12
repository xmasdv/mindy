// UI and notification preferences kept by the store: the "mark as read" mode, the taskbar badge,
// notification switches and check intervals.
import { api } from "../api";
import { userMessage } from "../errors";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { clampSeconds, type ReadingSettings } from "../list-actions";
import { BADGE_KEY } from "../taskbar-badge";
import type { AccountsStore } from "../stores/accounts.svelte";
import { READING_KEY, type PrefsStore } from "../stores/prefs.svelte";
import type { ReaderStore } from "../stores/reader.svelte";

/** What the preference flows read and write: the preferences, the accounts they check, and the open message's read timer. */
export interface PrefsContext {
  readonly accounts: AccountsStore;
  readonly prefs: PrefsStore;
  readonly reader: ReaderStore;
  syncTaskbarBadge(): void;
}

export function setTaskbarBadge(s: PrefsContext, enabled: boolean) {
  s.prefs.taskbarBadge = enabled;
  s.syncTaskbarBadge();
  try {
    localStorage.setItem(BADGE_KEY, String(enabled));
  } catch {
    /* storage unavailable */
  }
}

export function setReading(s: PrefsContext, next: Partial<ReadingSettings>) {
  s.prefs.reading = { mode: next.mode ?? s.prefs.reading.mode, seconds: clampSeconds(next.seconds ?? s.prefs.reading.seconds) };
  try {
    localStorage.setItem(READING_KEY, JSON.stringify(s.prefs.reading));
  } catch {
    /* storage unavailable */
  }
  if (s.prefs.reading.mode !== "delay") clearTimeout(s.reader.readTimer);
}

export async function setNotificationSound(s: PrefsContext, enabled: boolean) {
  const before = s.prefs.notificationSound;
  s.prefs.notificationSound = enabled;
  try {
    await api.setNotificationSound(enabled);
  } catch (e) {
    s.prefs.notificationSound = before;
    toasts.error(tr(`Could not change the notification sound: ${userMessage(e)}`, `No se pudo cambiar el sonido de las notificaciones: ${userMessage(e)}`));
  }
}

export async function setNotifications(s: PrefsContext, enabled: boolean) {
  const before = s.prefs.notificationsEnabled;
  s.prefs.notificationsEnabled = enabled;
  try {
    await api.setNotificationsEnabled(enabled);
  } catch (e) {
    s.prefs.notificationsEnabled = before;
    toasts.error(tr(`Could not change notifications: ${userMessage(e)}`, `No se pudieron cambiar las notificaciones: ${userMessage(e)}`));
  }
}

/** Changes how often one account checks for new mail; the backend restarts its watcher. */
export async function setCheckInterval(s: PrefsContext, accountId: string, minutes: number | null) {
  const account = s.accounts.find(accountId);
  if (!account) return;
  const before = account.checkMinutes ?? null;
  account.checkMinutes = minutes;
  try {
    await api.setCheckInterval(accountId, minutes);
  } catch (e) {
    account.checkMinutes = before;
    toasts.error(tr(`Could not change how often mail is checked: ${userMessage(e)}`, `No se pudo cambiar cada cuánto se busca correo: ${userMessage(e)}`));
  }
}

/** A notification button (Reply / Flag / Delete) that could not run: the app's usual error toast. */
export function reportToastError(action: string, error: unknown) {
  const [en, es] = action === "delete" ? ["delete the message", "eliminar el mensaje"] : action === "flag" ? ["flag the message", "destacar el mensaje"] : ["reply to the message", "responder al mensaje"];
  toasts.error(tr(`Could not ${en} from the notification: ${userMessage(error)}`, `No se pudo ${es} desde la notificación: ${userMessage(error)}`));
}
