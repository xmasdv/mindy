// Desktop shell glue: opening mail from a notification or the tray, the
// notification buttons (Reply / Flag / Delete) and the General preferences
// (keep in tray, start with Windows).
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { isTauri, onShellEvents } from "./api";
import { finishPendingSends } from "./pending-send";
import { userMessage } from "./errors";
import { refOf, type GeneralSettings, type MessageRef, type OpenMessageTarget } from "./types";

/** The parts of the mail store the shell drives (kept narrow so it is testable). */
export interface ShellMail {
  accounts: { id: string }[];
  selectFolder(accountId: string, folder: string): Promise<void>;
  /** Opens the message with exactly this ref when the list on screen holds it; false otherwise. */
  openByRef(ref: MessageRef): Promise<boolean>;
  startCompose(mode: "new" | "reply"): void;
  /** Shows the app's usual error toast for a failed notification button (`error` is a typed IPC error). */
  reportToastError(action: string, error: unknown): void;
}

/**
 * A clicked notification: show the folder (the account's Inbox) and, for a
 * single message, open it by its ref. A grouped notice is a folder target and stops at the Inbox.
 */
export async function openNotificationTarget(mail: ShellMail, target: OpenMessageTarget): Promise<void> {
  if (!mail.accounts.some((a) => a.id === target.accountId)) return;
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
  if (!mail.accounts.some((a) => a.id === ref.accountId)) return;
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

/**
 * Event `shell:quit-requested` (tray Quit): finish every pending send first. They are dispatched at once; if
 * all succeed the app quits (`quit_app`), so with nothing pending Quit is instant. If one fails, the normal
 * path has restored it on screen with its error and the app stays open: `cancel_quit` stops the backend's
 * 15 s fallback (which otherwise exits regardless, so Quit can never hang) and brings the window forward.
 */
export async function finishAndQuit(finish: () => Promise<boolean> = finishPendingSends): Promise<void> {
  let ok = false;
  try {
    ok = await finish();
  } catch {
    /* treated as a failure: stay open */
  }
  if (ok) await invoke("quit_app");
  else await invoke("cancel_quit");
}

/** Listens for tray, notification and notification-button events; returns the cleanup function. */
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
