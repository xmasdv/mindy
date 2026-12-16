import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { mockInvoke } from "./mock";
import type { UnifiedPage } from "./types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const page = (messages: UnifiedPage["messages"] = []): UnifiedPage => ({ messages, cursor: null, failures: [], total: messages.length });

describe("unified views", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    mail.list.unifiedView = "all";
    mail.list.unified = false;
  });

  it("opens all inboxes through per-account INBOX listings", async () => {
    mail.accounts.items = [{ id: "a", email: "a@x" }] as never;
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    const list = vi.spyOn(api, "listMessages").mockResolvedValue({ folder: "INBOX", total: 0, page: 0, pageSize: 50, uidValidity: 1, messages: [] });
    const search = vi.spyOn(api, "searchUnified").mockResolvedValue(page());
    await mail.selectUnified();
    expect(list).toHaveBeenCalledWith("a", "INBOX", 0, 50);
    expect(search).not.toHaveBeenCalled();
    expect(mail.list.unified).toBe(true);
    expect(mail.list.unifiedView).toBe("all");
    expect(mail.unifiedTitle).toBe("All inboxes");
  });

  it.each([
    ["unseen", "Unread"],
    ["flagged", "Flagged"],
  ] as const)("opens the %s view through the unified search", async (view, title) => {
    const list = vi.spyOn(api, "listMessages");
    const search = vi.spyOn(api, "searchUnified").mockResolvedValue(page([
      { uid: 1, subject: "x", from: [], to: [], date: null, seen: false, flagged: true, answered: false, hasAttachments: false, size: 1, senderVerified: false, uidValidity: 1, accountId: "a", folder: "INBOX" },
    ]));
    await mail.selectUnified(view);
    expect(search).toHaveBeenCalledWith(view);
    expect(list).not.toHaveBeenCalled();
    expect(mail.list.unifiedView).toBe(view);
    expect(mail.unifiedTitle).toBe(title);
    expect(mail.list.messages).toHaveLength(1);
    expect(mail.list.hasMore).toBe(false);
  });

  it("leaves the unified views when a folder is selected", async () => {
    vi.spyOn(api, "searchUnified").mockResolvedValue(page());
    vi.spyOn(api, "listMessages").mockResolvedValue({ folder: "INBOX", total: 0, page: 0, pageSize: 50, uidValidity: null, messages: [] });
    await mail.selectUnified("unseen");
    await mail.selectFolder("a", "INBOX");
    expect(mail.list.unified).toBe(false);
  });
});

describe("browser preview search_unified", () => {
  it("returns only unread INBOX messages across accounts, newest first, tagged with account", async () => {
    const result = (await mockInvoke("search_unified", { criterion: "unseen", limit: null })) as UnifiedPage;
    expect(result.messages.length).toBeGreaterThan(0);
    expect(result.messages.every((m) => !m.seen && m.folder === "INBOX" && !!m.accountId)).toBe(true);
    expect(new Set(result.messages.map((m) => m.accountId)).size).toBeGreaterThan(1);
    const dates = result.messages.map((m) => m.date ?? "");
    expect([...dates].sort().reverse()).toEqual(dates);
    expect(result.cursor).toBeNull();
  });

  it("returns only flagged messages and rejects unknown criteria", async () => {
    const result = (await mockInvoke("search_unified", { criterion: "flagged" })) as UnifiedPage;
    expect(result.messages.length).toBeGreaterThan(0);
    expect(result.messages.every((m) => m.flagged)).toBe(true);
    await expect(mockInvoke("search_unified", { criterion: "all" })).rejects.toMatchObject({ kind: "invalid" });
  });
});
