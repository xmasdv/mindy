import { describe, expect, it, vi } from "vitest";
import { applyGeneralSetting, connectShell, openNotificationTarget, runToastAction, type ShellMail, type ToastActionEvent } from "./app-shell";
import { mockInvoke } from "./mock";

function fakeMail(accounts = ["a", "b"], opts: { validity?: number | null; hasMessage?: boolean } = {}) {
  const calls: string[] = [];
  const mail: ShellMail = {
    accounts: accounts.map((id) => ({ id })),
    openUid: null,
    loadedValidity: opts.validity === undefined ? 7 : opts.validity,
    selectFolder: vi.fn(async (account: string, folder: string) => void calls.push(`select ${account} ${folder}`)),
    open: vi.fn(async (uid: number) => {
      calls.push(`open ${uid}`);
      if (opts.hasMessage !== false) mail.openUid = uid;
    }),
    startCompose: vi.fn((mode: string) => void calls.push(`compose ${mode}`)),
    reportToastError: vi.fn((action: string, message: string) => void calls.push(`error ${action}: ${message}`)),
  };
  return { mail, calls };
}

describe("notification click target", () => {
  it("selects the account's INBOX and then opens the message", async () => {
    const { mail, calls } = fakeMail();
    await openNotificationTarget(mail, { accountId: "b", folder: "INBOX", uid: 42 });
    expect(calls).toEqual(["select b INBOX", "open 42"]);
  });

  it("opens only the Inbox for a grouped notice", async () => {
    const { mail, calls } = fakeMail();
    await openNotificationTarget(mail, { accountId: "a", folder: "INBOX", uid: null });
    expect(calls).toEqual(["select a INBOX"]);
  });

  it("ignores an account that no longer exists", async () => {
    const { mail, calls } = fakeMail();
    await openNotificationTarget(mail, { accountId: "gone", folder: "INBOX", uid: 1 });
    expect(calls).toEqual([]);
  });
});

const replyEvent = (over: Partial<ToastActionEvent> = {}): ToastActionEvent => ({
  action: "reply", accountId: "b", folder: "INBOX", uid: 42, uidValidity: 7, ...over,
});

describe("notification Reply button", () => {
  it("opens the message and starts a reply to it", async () => {
    const { mail, calls } = fakeMail();
    await runToastAction(mail, replyEvent());
    expect(calls).toEqual(["select b INBOX", "open 42", "compose reply"]);
  });

  it("replies when the notification's UIDVALIDITY is unknown", async () => {
    const { mail, calls } = fakeMail();
    await runToastAction(mail, replyEvent({ uidValidity: null }));
    expect(calls).toEqual(["select b INBOX", "open 42", "compose reply"]);
  });

  it("refuses a UID from another generation of the folder and shows the error", async () => {
    const { mail, calls } = fakeMail(["a", "b"], { validity: 8 });
    await runToastAction(mail, replyEvent());
    expect(calls).toEqual(["select b INBOX", "error reply: The folder changed on the server; refresh the list and try again"]);
  });

  it("reports a message that is no longer in the folder instead of composing", async () => {
    const { mail, calls } = fakeMail(["a", "b"], { hasMessage: false });
    await runToastAction(mail, replyEvent());
    expect(calls).toEqual(["select b INBOX", "open 42", "error reply: The message is no longer in the folder"]);
  });

  it("ignores unknown accounts and actions that are not handled in the interface", async () => {
    const { mail, calls } = fakeMail();
    await runToastAction(mail, replyEvent({ accountId: "gone" }));
    await runToastAction(mail, replyEvent({ action: "delete" }));
    expect(calls).toEqual([]);
  });
});

describe("shell events", () => {
  it("routes backend events to the mail store and stops listening on cleanup", async () => {
    const { mail, calls } = fakeMail();
    const off = vi.fn();
    let handlers: { openMessage: (t: never) => void; compose: () => void } | undefined;
    const stop = await connectShell(mail, async (h) => {
      handlers = h as never;
      return off;
    });
    handlers!.compose();
    expect(calls).toEqual(["compose new"]);
    handlers!.openMessage({ accountId: "a", folder: "INBOX", uid: null } as never);
    await Promise.resolve();
    expect(calls).toContain("select a INBOX");
    stop();
    expect(off).toHaveBeenCalledOnce();
  });

  it("routes notification button events: Reply to the handler, a failed Flag or Delete to the error toast", async () => {
    const { mail, calls } = fakeMail();
    const offMain = vi.fn();
    const offToast = vi.fn();
    let toast: { action: (e: ToastActionEvent) => void; failed: (e: { action: string; message: string }) => void } | undefined;
    const stop = await connectShell(
      mail,
      async () => offMain,
      async (h) => {
        toast = h;
        return offToast;
      },
    );
    toast!.action(replyEvent());
    toast!.failed({ action: "delete", message: "There is no Trash folder, so nothing was deleted" });
    await vi.waitFor(() => expect(calls).toContain("compose reply"));
    expect(calls).toContain("error delete: There is no Trash folder, so nothing was deleted");
    stop();
    expect(offMain).toHaveBeenCalledOnce();
    expect(offToast).toHaveBeenCalledOnce();
  });
});

describe("general settings", () => {
  const before = { keepInTray: true, autostart: false };

  it("applies a change once the backend accepted it", async () => {
    const save = vi.fn().mockResolvedValue(null);
    const result = await applyGeneralSetting(before, "autostart", true, save);
    expect(save).toHaveBeenCalledWith(true);
    expect(result).toEqual({ settings: { keepInTray: true, autostart: true }, error: null });
    expect(before.autostart).toBe(false);
  });

  it("keeps the previous value and reports the error when saving fails", async () => {
    const save = vi.fn().mockRejectedValue(new Error("registry denied"));
    const result = await applyGeneralSetting(before, "keepInTray", false, save);
    expect(result).toEqual({ settings: before, error: "registry denied" });
  });
});

describe("browser preview backend", () => {
  it("defaults to keeping Mindy in the tray and not starting with Windows", async () => {
    expect(await mockInvoke("get_general_settings", {})).toEqual({ keepInTray: true, autostart: false });
  });

  it("remembers the changed preferences and accepts the tray unread count", async () => {
    await mockInvoke("set_keep_in_tray", { enabled: false });
    await mockInvoke("set_autostart", { enabled: true });
    expect(await mockInvoke("set_tray_unread", { count: 3 })).toBeNull();
    expect(await mockInvoke("get_general_settings", {})).toEqual({ keepInTray: false, autostart: true });
  });
});
