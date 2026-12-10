// Desktop shell glue: opening mail from a notification or the tray, and the
// General preferences (keep in tray, start with Windows).
import { errorMessage, onShellEvents } from "./api";
import type { GeneralSettings, OpenMessageTarget } from "./types";

/** The parts of the mail store the shell drives (kept narrow so it is testable). */
export interface ShellMail {
  accounts: { id: string }[];
  selectFolder(accountId: string, folder: string): Promise<void>;
  open(uid: number): Promise<void>;
  startCompose(mode: "new"): void;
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

type Subscribe = (handlers: { openMessage: (target: OpenMessageTarget) => void; compose: () => void }) => Promise<() => void>;

/** Listens for tray and notification events; returns the cleanup function. */
export async function connectShell(mail: ShellMail, subscribe: Subscribe = onShellEvents): Promise<() => void> {
  return subscribe({
    openMessage: (target) => void openNotificationTarget(mail, target),
    compose: () => mail.startCompose("new"),
  });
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
