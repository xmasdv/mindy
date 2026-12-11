// Desktop shell glue: opening mail from a notification or the tray, the
// notification buttons (Reply / Flag / Delete) and the General preferences
// (keep in tray, start with Windows).
import { listen } from "@tauri-apps/api/event";
import { errorMessage, isTauri, onShellEvents } from "./api";
import type { GeneralSettings, OpenMessageTarget } from "./types";

/** The parts of the mail store the shell drives (kept narrow so it is testable). */
export interface ShellMail {
  accounts: { id: string }[];
  /** The message open in the reader (its UID outside the unified list). */
  openUid: number | null;
  /** UIDVALIDITY of the folder list on screen, if the server reported one. */
  loadedValidity: number | null;
  selectFolder(accountId: string, folder: string): Promise<void>;
  open(uid: number): Promise<void>;
  startCompose(mode: "new" | "reply"): void;
  /** Shows the app's usual error toast for a failed notification button. */
  reportToastError(action: string, message: string): void;
}

/**
 * A clicked notification: show the folder (the account's Inbox) and, for a
 * single message, open it. A grouped notice carries no UID and stops at the Inbox.
 */
export async function openNotificationTarget(mail: ShellMail, target: OpenMessageTarget): Promise<void> {
  if (!mail.accounts.some((a) => a.id === target.accountId)) return;
  await mail.selectFolder(target.accountId, target.folder || "INBOX");
  if (target.uid !== null) await mail.open(target.uid);
}

/** Event `shell:toast-action`: the notification's Reply button (Flag and Delete run in the backend). */
export interface ToastActionEvent {
  action: string;
  accountId: string;
  folder: string;
  uid: number;
  /** The folder generation the notification was shown under; null when unknown. */
  uidValidity: number | null;
}

/** Event `shell:toast-error`: a Flag or Delete button that failed in the backend. */
export interface ToastErrorEvent {
  action: string;
  message: string;
}

/**
 * The Reply button: open the message and start a reply to it. The UID is only
 * trusted while the folder's UIDVALIDITY is the one the notification was shown
 * under; otherwise nothing is opened and the usual error toast appears.
 */
export async function runToastAction(mail: ShellMail, event: ToastActionEvent): Promise<void> {
  if (event.action !== "reply") return;
  if (!mail.accounts.some((a) => a.id === event.accountId)) return;
  await mail.selectFolder(event.accountId, event.folder || "INBOX");
  if (event.uidValidity !== null && mail.loadedValidity !== null && event.uidValidity !== mail.loadedValidity) {
    mail.reportToastError("reply", "The folder changed on the server; refresh the list and try again");
    return;
  }
  await mail.open(event.uid);
  if (mail.openUid !== event.uid) {
    mail.reportToastError("reply", "The message is no longer in the folder");
    return;
  }
  mail.startCompose("reply");
}

type Subscribe = (handlers: { openMessage: (target: OpenMessageTarget) => void; compose: () => void }) => Promise<() => void>;
type SubscribeToasts = (handlers: {
  action: (event: ToastActionEvent) => void;
  failed: (event: ToastErrorEvent) => void;
}) => Promise<() => void>;

/** Subscribes to the notification buttons' events. A no-op outside Tauri. */
export async function onToastEvents(handlers: {
  action: (event: ToastActionEvent) => void;
  failed: (event: ToastErrorEvent) => void;
}): Promise<() => void> {
  if (!isTauri) return () => {};
  const offs = await Promise.all([
    listen<ToastActionEvent>("shell:toast-action", (e) => handlers.action(e.payload)),
    listen<ToastErrorEvent>("shell:toast-error", (e) => handlers.failed(e.payload)),
  ]);
  return () => offs.forEach((off) => off());
}

/** Listens for tray, notification and notification-button events; returns the cleanup function. */
export async function connectShell(
  mail: ShellMail,
  subscribe: Subscribe = onShellEvents,
  subscribeToasts: SubscribeToasts = onToastEvents,
): Promise<() => void> {
  const offs = await Promise.all([
    subscribe({
      openMessage: (target) => void openNotificationTarget(mail, target),
      compose: () => mail.startCompose("new"),
    }),
    subscribeToasts({
      action: (event) => void runToastAction(mail, event),
      failed: (event) => mail.reportToastError(event.action, event.message),
    }),
  ]);
  return () => offs.forEach((off) => off());
}

export interface GeneralChange {
  settings: GeneralSettings;
  /** Set when the backend refused the change; `settings` is then unchanged. */
  error: string | null;
}

/** Saves one preference; on failure the previous value is kept. Never mutates `current`. */
export async function applyGeneralSetting(
  current: GeneralSettings,
  key: keyof GeneralSettings,
  value: boolean,
  save: (value: boolean) => Promise<unknown>,
): Promise<GeneralChange> {
  try {
    await save(value);
    return { settings: { ...current, [key]: value }, error: null };
  } catch (e) {
    return { settings: current, error: errorMessage(e) };
  }
}
