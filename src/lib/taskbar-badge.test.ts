import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { badgeCount, createBadgeSync } from "./taskbar-badge";

vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string) => en,
  currentLocale: () => "en",
}));

describe("badge count", () => {
  it("is the total, or 0 when the setting is off", () => {
    expect(badgeCount(42, true)).toBe(42);
    expect(badgeCount(42, false)).toBe(0);
    expect(badgeCount(-3, true)).toBe(0);
  });
});

describe("badge sync", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("debounces and skips repeats", () => {
    const send = vi.fn(() => Promise.resolve());
    const sync = createBadgeSync(send, 300);
    sync.update(1, true);
    sync.update(2, true);
    sync.update(3, true);
    vi.advanceTimersByTime(299);
    expect(send).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenCalledWith(3);
    sync.update(3, true);
    vi.advanceTimersByTime(400);
    expect(send).toHaveBeenCalledTimes(1);
  });

  it("clears the badge when disabled", () => {
    const send = vi.fn(() => Promise.resolve());
    const sync = createBadgeSync(send, 300);
    sync.update(5, true);
    vi.advanceTimersByTime(300);
    sync.update(5, false);
    vi.advanceTimersByTime(300);
    expect(send).toHaveBeenLastCalledWith(0);
  });
});

describe("store badge", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    mail.accounts.items = [];
    mail.accounts.status = {};
    mail.setTaskbarBadge(true);
  });

  it("follows unread changes and respects the setting", async () => {
    const spy = vi.spyOn(api, "setTaskbarBadge").mockResolvedValue(null);
    const unseen = { a: 2, b: 3 } as Record<string, number>;
    vi.spyOn(api, "folderStatus").mockImplementation(async (id: string) => [{ path: "INBOX", unseen: unseen[id], total: 10 }] as never);
    mail.accounts.items = [{ id: "a" }, { id: "b" }] as never;
    mail.accounts.status = {};
    await mail.refreshStatus("a");
    await mail.refreshStatus("b");
    vi.advanceTimersByTime(300);
    expect(spy).toHaveBeenLastCalledWith(5);
    unseen.a = 7;
    await mail.refreshStatus("a");
    vi.advanceTimersByTime(300);
    expect(spy).toHaveBeenLastCalledWith(10);
    mail.setTaskbarBadge(false);
    vi.advanceTimersByTime(300);
    expect(spy).toHaveBeenLastCalledWith(0);
    unseen.a = 8;
    await mail.refreshStatus("a");
    vi.advanceTimersByTime(300);
    expect(spy).toHaveBeenLastCalledWith(0);
    mail.setTaskbarBadge(true);
    vi.advanceTimersByTime(300);
    expect(spy).toHaveBeenLastCalledWith(11);
  });
});
