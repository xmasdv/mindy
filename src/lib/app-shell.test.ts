import { describe, expect, it, vi } from "vitest";
import { applyGeneralSetting, connectShell, openNotificationTarget, runToastAction, type ShellMail, type ToastActionEvent } from "./app-shell";
import { mockInvoke } from "./mock";
import { userMessage } from "./errors";
import { ref, typedError } from "./test-support";
import type { MessageRef } from "./types";

function fakeMail(accounts = ["a", "b"], opts: { hasMessage?: boolean } = {}) {
  const calls: string[] = [];
  const mail: ShellMail = {
    accounts: { items: accounts.map((id) => ({ id })) },
    selectFolder: vi.fn(async (account: string, folder: string) => void calls.push(`select ${account} ${folder}`)),
    // Opens by the exact ref only when the list on screen holds it.
    openByRef: vi.fn(async (r: MessageRef) => {
      calls.push(`open ${r.uid}@${r.uidValidity}`);
      return opts.hasMessage !== false;
    }),
    startCompose: vi.fn((mode: string) => void calls.push(`compose ${mode}`)),
    reportToastError: vi.fn((action: string, error: unknown) => void calls.push(`error ${action}: ${(error as { kind: string }).kind}`)),
  };
  return { mail, calls };
}

describe("notification click target", () => {
  it("selects the account's INBOX and then opens the message by its ref", async () => {
    const { mail, calls } = fakeMail();
    await openNotificationTarget(mail, { kind: "message", ...ref("b", "INBOX", 42, 7) });
    expect(calls).toEqual(["select b INBOX", "open 42@7"]);
    expect(mail.openByRef).toHaveBeenCalledExactlyOnceWith(ref("b", "INBOX", 42, 7));
  });

  it("opens only the Inbox for a grouped notice", async () => {
    const { mail, calls } = fakeMail();
    await openNotificationTarget(mail, { kind: "folder", accountId: "a", folder: "INBOX" });
    expect(calls).toEqual(["select a INBOX"]);
  });

  it("ignores an account that no longer exists", async () => {
    const { mail, calls } = fakeMail();
    await openNotificationTarget(mail, { kind: "message", ...ref("gone", "INBOX", 1) });
    expect(calls).toEqual([]);
  });
});

const replyEvent = (over: Partial<ToastActionEvent> = {}): ToastActionEvent => ({
  action: "reply", ...ref("b", "INBOX", 42, 7), ...over,
});

describe("notification Reply button", () => {
  it("opens the message by its ref and starts a reply to it", async () => {
    const { mail, calls } = fakeMail();
    await runToastAction(mail, replyEvent());
    expect(calls).toEqual(["select b INBOX", "open 42@7", "compose reply"]);
  });

  it("never opens a message of another generation of the folder: the usual error toast appears instead", async () => {
    const { mail, calls } = fakeMail(["a", "b"], { hasMessage: false });
    await runToastAction(mail, replyEvent());
    expect(calls).toEqual(["select b INBOX", "open 42@7", "error reply: stale_folder"]);
  });

  it("ignores unknown accounts and actions that are not handled in the interface", async () => {
    const { mail, calls } = fakeMail();
    await runToastAction(mail, replyEvent(ref("gone", "INBOX", 42, 7)));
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
    handlers!.openMessage({ kind: "folder", accountId: "a", folder: "INBOX" } as never);
    await Promise.resolve();
    expect(calls).toContain("select a INBOX");
    stop();
    expect(off).toHaveBeenCalledOnce();
  });

  it("routes notification button events: Reply to the handler, a failed Flag or Delete to the error toast", async () => {
    const { mail, calls } = fakeMail();
    const offMain = vi.fn();
    const offToast = vi.fn();
    let toast: { action: (e: ToastActionEvent) => void; failed: (e: { action: string; error: unknown }) => void } | undefined;
    const stop = await connectShell(
      mail,
      async () => offMain,
      async (h) => {
        toast = h;
        return offToast;
      },
    );
    toast!.action(replyEvent());
    toast!.failed({ action: "delete", error: { kind: "special_folder_missing", detail: "trash" } });
    await vi.waitFor(() => expect(calls).toContain("compose reply"));
    expect(calls).toContain("error delete: special_folder_missing");
    stop();
    expect(offMain).toHaveBeenCalledOnce();
    expect(offToast).toHaveBeenCalledOnce();
  });
});

describe("general settings", () => {
  const before = { keepInTray: true, autostart: false, conversations: false };

  it("applies a change once the backend accepted it", async () => {
    const save = vi.fn().mockResolvedValue(null);
    const result = await applyGeneralSetting(before, "autostart", true, save);
    expect(save).toHaveBeenCalledWith(true);
    expect(result).toEqual({ settings: { keepInTray: true, autostart: true, conversations: false }, error: null });
    expect(before.autostart).toBe(false);
  });

  it("keeps the previous value and reports the error when saving fails", async () => {
    const save = vi.fn().mockRejectedValue(typedError("storage"));
    const result = await applyGeneralSetting(before, "keepInTray", false, save);
    expect(result).toEqual({ settings: before, error: userMessage(typedError("storage")) });
  });
});

describe("browser preview backend", () => {
  it("defaults to keeping Mindy in the tray, not starting with Windows, and conversations off", async () => {
    expect(await mockInvoke("get_general_settings", {})).toEqual({ keepInTray: true, autostart: false, conversations: false });
  });

  it("remembers the changed preferences and accepts the tray unread count", async () => {
    await mockInvoke("set_keep_in_tray", { enabled: false });
    await mockInvoke("set_autostart", { enabled: true });
    await mockInvoke("set_conversations", { enabled: true });
    expect(await mockInvoke("set_tray_unread", { count: 3 })).toBeNull();
    expect(await mockInvoke("get_general_settings", {})).toEqual({ keepInTray: false, autostart: true, conversations: true });
  });
});
