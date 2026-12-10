import { describe, expect, it, vi } from "vitest";
import { applyGeneralSetting, connectShell, openNotificationTarget, type ShellMail } from "./app-shell";
import { mockInvoke } from "./mock";

function fakeMail(accounts = ["a", "b"]) {
  const calls: string[] = [];
  const mail: ShellMail = {
    accounts: accounts.map((id) => ({ id })),
    selectFolder: vi.fn(async (account: string, folder: string) => void calls.push(`select ${account} ${folder}`)),
    open: vi.fn(async (uid: number) => void calls.push(`open ${uid}`)),
    startCompose: vi.fn((mode: string) => void calls.push(`compose ${mode}`)),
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
