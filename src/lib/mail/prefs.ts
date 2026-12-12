// UI and notification preferences kept by the store: the "mark as read" mode, the taskbar badge,
// notification switches and check intervals.
import { api } from "../api";
import { userMessage } from "../errors";
import { tr } from "#lib/locale.svelte";
import { toasts } from "../toast.svelte";
import { clampSeconds, parseReading, type ReadingSettings } from "../list-actions";
import { BADGE_KEY, parseBadgeSetting } from "../taskbar-badge";
import type { MailStore } from "../store.svelte";

export const READING_KEY = "mindy.ui.reading";

export function loadTaskbarBadge(): boolean {
  try {
    return parseBadgeSetting(localStorage.getItem(BADGE_KEY));
  } catch {
    return true;
  }
}

export function loadReading(): ReadingSettings {
  try {
    return parseReading(localStorage.getItem(READING_KEY));
  } catch {
    return parseReading(null);
  }
}

export function setTaskbarBadge(s: MailStore, enabled: boolean) {
  s.taskbarBadge = enabled;
  s.syncTaskbarBadge();
  try {
    localStorage.setItem(BADGE_KEY, String(enabled));
  } catch {
    /* storage unavailable */
  }
}

export function setReading(s: MailStore, next: Partial<ReadingSettings>) {
  s.reading = { mode: next.mode ?? s.reading.mode, seconds: clampSeconds(next.seconds ?? s.reading.seconds) };
  try {
    localStorage.setItem(READING_KEY, JSON.stringify(s.reading));
  } catch {
    /* storage unavailable */
  }
  if (s.reading.mode !== "delay") clearTimeout(s.reader.readTimer);
}

export async function setNotificationSound(s: MailStore, enabled: boolean) {
  const before = s.notificationSound;
  s.notificationSound = enabled;
  try {
    await api.setNotificationSound(enabled);
  } catch (e) {
    s.notificationSound = before;
    toasts.error(tr(`Could not change the notification sound: ${userMessage(e)}`, `No se pudo cambiar el sonido de las notificaciones: ${userMessage(e)}`));
  }
}

export async function setNotifications(s: MailStore, enabled: boolean) {
  const before = s.notificationsEnabled;
  s.notificationsEnabled = enabled;
  try {
    await api.setNotificationsEnabled(enabled);
  } catch (e) {
    s.notificationsEnabled = before;
    toasts.error(tr(`Could not change notifications: ${userMessage(e)}`, `No se pudieron cambiar las notificaciones: ${userMessage(e)}`));
  }
}

/** Changes how often one account checks for new mail; the backend restarts its watcher. */
export async function setCheckInterval(s: MailStore, accountId: string, minutes: number | null) {
  const account = s.accounts.find((a) => a.id === accountId);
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
