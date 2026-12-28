// UI and notification preferences kept by the store: the "mark as read" mode, the taskbar badge,
// notification switches and check intervals.
import { api } from "../api";
import { userMessage } from "../errors";
import { t } from "#lib/i18n";
import { toasts } from "../toast.svelte";
import { clampSeconds, type ReadingSettings } from "../list-actions";
import { saveForgottenAttachmentCheck } from "../forgotten-attachment";
import { BADGE_KEY } from "../taskbar-badge";
import type { AccountsStore } from "../stores/accounts.svelte";
import type { ListStore } from "../stores/list.svelte";
import { READING_KEY, type PrefsStore } from "../stores/prefs.svelte";
import type { ReaderStore } from "../stores/reader.svelte";

/** What the preference flows read and write: the preferences, the accounts they check, and the open message's read timer. */
export interface PrefsContext {
  readonly accounts: AccountsStore;
  readonly list?: ListStore;
  readonly prefs: PrefsStore;
  readonly reader: ReaderStore;
  refresh?(): Promise<void>;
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

export function setForgottenAttachmentCheck(s: PrefsContext, enabled: boolean) {
  s.prefs.forgottenAttachmentCheck = enabled;
  saveForgottenAttachmentCheck(enabled);
}

export async function setNotificationSound(s: PrefsContext, enabled: boolean) {
  const before = s.prefs.notificationSound;
  s.prefs.notificationSound = enabled;
  try {
    await api.setNotificationSound(enabled);
  } catch (e) {
    s.prefs.notificationSound = before;
    toasts.error(t("mail.prefs.soundFailed", { reason: userMessage(e) }));
  }
}

export async function setNotifications(s: PrefsContext, enabled: boolean) {
  const before = s.prefs.notificationsEnabled;
  s.prefs.notificationsEnabled = enabled;
  try {
    await api.setNotificationsEnabled(enabled);
  } catch (e) {
    s.prefs.notificationsEnabled = before;
    toasts.error(t("mail.prefs.notificationsFailed", { reason: userMessage(e) }));
  }
}

export async function setConversations(s: PrefsContext, enabled: boolean) {
  const before = s.prefs.conversations;
  s.prefs.conversations = enabled;
  try {
    await api.setConversations(enabled);
    if (!s.list?.unified && !s.list?.searchActive && s.list?.current && s.refresh) {
      await s.refresh();
    }
  } catch (e) {
    s.prefs.conversations = before;
    toasts.error(t("mail.prefs.conversationsFailed", { reason: userMessage(e) }));
  }
}

export async function setListAuthenticityMarker(s: PrefsContext, enabled: boolean) {
  const before = s.prefs.listAuthenticityMarker;
  s.prefs.listAuthenticityMarker = enabled;
  try {
    await api.setListAuthenticityMarker(enabled);
  } catch (e) {
    s.prefs.listAuthenticityMarker = before;
    toasts.error(t("settings.changeFailed", { reason: userMessage(e) }));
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
    toasts.error(t("mail.prefs.checkIntervalFailed", { reason: userMessage(e) }));
  }
}

/** A notification button (Reply / Flag / Delete) that could not run: the app's usual error toast. */
export function reportToastError(action: string, error: unknown) {
  const key = action === "delete"
    ? "mail.prefs.toastDeleteFailed"
    : action === "flag"
      ? "mail.prefs.toastFlagFailed"
      : "mail.prefs.toastReplyFailed";
  toasts.error(t(key, { reason: userMessage(error) }));
}
