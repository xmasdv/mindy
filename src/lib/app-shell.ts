// Desktop shell glue: opening mail from a notification or the tray, the
// notification buttons (Reply / Flag / Delete) and the General preferences
// (keep in tray, start with Windows).
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { api, isTauri, onShellEvents } from "./api";
import { connectComposeWindows, prepareComposeWindowsForQuit } from "./compose-windows";
import { connectOsOpen } from "./os-open";
import { beginClosing, endClosing, isSendBusy } from "./pending-send";
import { t } from "#lib/i18n";
import { toasts } from "./toast.svelte";
import { userMessage } from "./errors";
import { refOf, type GeneralSettings, type MailtoDraft, type MessageRef, type OpenMessageTarget } from "./types";

/** The parts of the mail store the shell drives (kept narrow so it is testable). */
export interface ShellMail {
  accounts: { readonly items: readonly { id: string }[]; readonly loaded?: boolean };
  loadAccounts?(): Promise<void>;
  selectFolder(accountId: string, folder: string): Promise<void>;
  /** Opens the message with exactly this ref when the list on screen holds it; false otherwise. */
  openByRef(ref: MessageRef): Promise<boolean>;
  startCompose(mode: "new" | "reply"): void;
  composeMailto?(draft: MailtoDraft): void;
  /** Shows the app's usual error toast for a failed notification button (`error` is a typed IPC error). */
  reportToastError(action: string, error: unknown): void;
  draftsChanged?(accountId: string): Promise<void>;
}

/**
 * A clicked notification: show the folder (the account's Inbox) and, for a
 * single message, open it by its ref. A grouped notice is a folder target and stops at the Inbox.
 */
export async function openNotificationTarget(mail: ShellMail, target: OpenMessageTarget): Promise<void> {
  if (!mail.accounts.items.some((a) => a.id === target.accountId)) return;
  await mail.selectFolder(target.accountId, target.folder || "INBOX");
  if (target.kind === "message") await mail.openByRef(refOf(target));
}

/** Event `shell:toast-action`: the notification's Reply button (Flag and Delete run in the backend). */
export type ToastActionEvent = {
  action: string;
} & MessageRef; // the message the notification was shown for, its generation included (flattened ref fields)

/** Event `shell:toast-error`: a Flag or Delete button that failed in the backend. */
export interface ToastErrorEvent {
  action: string;
  /** The backend's typed error (`{ kind, detail?, message }`). */
  error: unknown;
}

/**
 * The Reply button: open the message and start a reply to it. The message is
 * opened by its ref, so a folder that changed generation since the notification
 * was shown opens nothing and the usual error toast appears.
 */
export async function runToastAction(mail: ShellMail, event: ToastActionEvent): Promise<void> {
  if (event.action !== "reply") return;
  const ref = refOf(event);
  if (!mail.accounts.items.some((a) => a.id === ref.accountId)) return;
  await mail.selectFolder(ref.accountId, ref.folder || "INBOX");
  if (!(await mail.openByRef(ref))) {
    mail.reportToastError("reply", { kind: "stale_folder" });
    return;
  }
  mail.startCompose("reply");
}

type Subscribe = (handlers: { openMessage: (target: OpenMessageTarget) => void; compose: () => void; quitRequested?: () => void }) => Promise<() => void>;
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

/** Tray Quit refuses while any send is being prepared or delivered, or while a compose window stays open. */
export async function finishAndQuit(
  prepareComposeWindows: () => Promise<boolean> = prepareComposeWindowsForQuit,
): Promise<void> {
  if (isSendBusy()) {
    toasts.info(t("send.quitWait"));
    await invoke("cancel_quit");
    return;
  }
  if (!beginClosing()) return;
  try {
    const ready = await prepareComposeWindows();
    if (!ready || isSendBusy()) {
      if (isSendBusy()) {
        toasts.info(t("send.quitWait"));
        await invoke("cancel_quit").catch(() => {});
      }
      return;
    }
    await invoke("quit_app");
  } finally {
    endClosing();
  }
}

/** Listens for tray, notification, notification-button, and compose-window events; returns the cleanup function. */
export async function connectShell(
  mail: ShellMail,
  subscribe: Subscribe = onShellEvents,
  subscribeToasts: SubscribeToasts = onToastEvents,
  quit: () => Promise<void> = finishAndQuit,
): Promise<() => void> {
  const offs = await Promise.all([
    subscribe({
      openMessage: (target) => void openNotificationTarget(mail, target),
      compose: () => mail.startCompose("new"),
      quitRequested: () => void quit().catch(() => {}),
    }),
    subscribeToasts({
      action: (event) => void runToastAction(mail, event),
      failed: (event) => mail.reportToastError(event.action, event.error),
    }),
    connectComposeWindows((accountId) => void mail.draftsChanged?.(accountId)),
    connectOsOpen({
      ensureAccounts: async () => {
        if (!mail.accounts.loaded && mail.loadAccounts) await mail.loadAccounts();
      },
      composeMailto: (draft) => mail.composeMailto?.(draft),
      openLocalEml: (localId) => api.openLocalEmlWindow(localId),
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
    return { settings: current, error: userMessage(e) };
  }
}
