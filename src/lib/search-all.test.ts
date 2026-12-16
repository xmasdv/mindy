import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { mail } from "./store.svelte";
import { mockInvoke } from "./mock";
import { activeFilterCount, defaultOptions, hasCriteria, parseScope, sinceFor, toFilters } from "./search-all";
import type { SearchFilters, UnifiedPage } from "./types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const none: SearchFilters = { from: null, since: null, hasAttachments: false, unread: false };
const now = new Date(2025, 6, 15, 10, 0, 0); // 15 July 2025, local time

describe("filter model", () => {
  it("turns date presets into a first day", () => {
    expect(sinceFor("any", "", now)).toBeNull();
    expect(sinceFor("7d", "", now)).toBe("2025-07-08");
    expect(sinceFor("30d", "", now)).toBe("2025-06-15");
    expect(sinceFor("year", "", now)).toBe("2025-01-01");
    expect(sinceFor("custom", "2024-02-29", now)).toBe("2024-02-29");
  });

  it("ignores an unusable custom date", () => {
    expect(sinceFor("custom", "", now)).toBeNull();
    expect(sinceFor("custom", "15/07/2025", now)).toBeNull();
  });

  it("builds the backend filters from the popover options", () => {
    const options = { ...defaultOptions(), from: "  ana ", date: "7d" as const, hasAttachments: true, unread: true, scope: "all" as const };
    expect(toFilters(options, now)).toEqual({ from: "ana", since: "2025-07-08", hasAttachments: true, unread: true });
    expect(toFilters(defaultOptions(), now)).toEqual(none);
  });

  it("needs text or a filter to search", () => {
    expect(hasCriteria("  ", none)).toBe(false);
    expect(hasCriteria("x", none)).toBe(true);
    expect(hasCriteria("", { ...none, unread: true })).toBe(true);
    expect(hasCriteria("", { ...none, from: "a" })).toBe(true);
  });

  it("counts active filters without the scope", () => {
    expect(activeFilterCount({ ...defaultOptions(), scope: "all" }, now)).toBe(0);
    expect(activeFilterCount({ ...defaultOptions(), from: "a", unread: true, date: "year" }, now)).toBe(3);
  });

  it("parses the stored scope", () => {
    expect(parseScope("all")).toBe("all");
    for (const bad of [null, "", "folders", 1]) expect(parseScope(bad)).toBe("inboxes");
  });
});

const row = (accountId: string, uid: number, folder = "INBOX") => ({
  uid, subject: "x", from: [], to: [], date: null, seen: false, flagged: false, answered: false, hasAttachments: false, size: 1, senderVerified: false, accountId, folder, uidValidity: 7,
});
const page = (messages: UnifiedPage["messages"] = [], failures: UnifiedPage["failures"] = []): UnifiedPage => ({ messages, cursor: null, failures, total: messages.length });

describe("store: search across accounts", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    mail.list.unified = false;
    mail.list.unifiedView = "all";
    mail.list.searchActive = false;
    mail.list.searchQuery = "";
  });

  it("opens the Search results view with account-tagged rows and per-account failures", async () => {
    const search = vi.spyOn(api, "searchAll").mockResolvedValue(page([row("a", 1), row("b", 1, "Work")], [{ accountId: "c", error: "offline", kind: "network" }]));
    const list = vi.spyOn(api, "listMessages");
    await mail.searchAll(" hola ", { ...none, unread: true }, "all");
    expect(search).toHaveBeenCalledWith("hola", { ...none, unread: true }, "all");
    expect(list).not.toHaveBeenCalled();
    expect(mail.list.unified).toBe(true);
    expect(mail.list.unifiedView).toBe("search");
    expect(mail.unifiedTitle).toBe("Search results");
    expect(mail.list.searchActive).toBe(true);
    expect(mail.list.messages).toHaveLength(2);
    // Same uid in two accounts/folders stays two distinct rows.
    expect(new Set(mail.list.messages.map((m) => m.id)).size).toBe(2);
    expect(mail.list.messages.every((m) => m.state === "live" && m.ref.accountId && m.ref.folder && m.ref.uidValidity === 7)).toBe(true);
    expect(mail.list.unifiedFailures).toEqual([{ accountId: "c", error: "offline", kind: "network" }]);
    expect(mail.list.hasMore).toBe(false);
  });

  it("does not search without text or filters", async () => {
    const search = vi.spyOn(api, "searchAll").mockResolvedValue(page());
    vi.spyOn(api, "listMessages").mockResolvedValue({ folder: "INBOX", total: 0, page: 0, pageSize: 50, uidValidity: 1, messages: [] });
    await mail.searchAll("  ", none, "inboxes");
    expect(search).not.toHaveBeenCalled();
    expect(mail.list.unifiedView).toBe("all");
    expect(mail.list.searchActive).toBe(false);
  });

  it("returns to All inboxes when the search is cleared", async () => {
    mail.accounts.items = [{ id: "a", email: "a@x" }] as never;
    vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);
    vi.spyOn(api, "searchAll").mockResolvedValue(page([row("a", 1)]));
    const list = vi.spyOn(api, "listMessages").mockResolvedValue({ folder: "INBOX", total: 0, page: 0, pageSize: 50, uidValidity: 1, messages: [] });
    await mail.searchAll("x", none, "inboxes");
    await mail.clearSearch();
    expect(list).toHaveBeenCalled();
    expect(mail.list.unifiedView).toBe("all");
    expect(mail.list.searchActive).toBe(false);
  });

  it("refresh repeats the same search", async () => {
    const search = vi.spyOn(api, "searchAll").mockResolvedValue(page([row("a", 1)]));
    await mail.searchAll("x", { ...none, from: "ana" }, "all");
    await mail.refresh();
    expect(search).toHaveBeenCalledTimes(2);
    expect(search).toHaveBeenLastCalledWith("x", { ...none, from: "ana" }, "all");
  });

  it("shows the error state when every call fails", async () => {
    vi.spyOn(api, "searchAll").mockRejectedValue(Object.assign(new Error("boom"), { kind: "timeout" }));
    await mail.searchAll("x", none, "inboxes");
    expect(mail.list.listError).toBe("The server took too long to answer. Try again.");
  });
});

describe("browser preview search_all", () => {
  const search = (query: string, filters: Partial<SearchFilters> = {}, scope = "inboxes") =>
    mockInvoke("search_all", { query, filters: { ...none, ...filters }, scope }) as Promise<UnifiedPage>;

  it("searches every account's inbox newest first with identity fields", async () => {
    const r = await search("sample message");
    expect(r.messages.length).toBeGreaterThan(0);
    expect(r.messages.length).toBeLessThanOrEqual(200);
    expect(new Set(r.messages.map((m) => m.accountId)).size).toBeGreaterThan(1);
    expect(r.messages.every((m) => m.folder === "INBOX" && m.uidValidity === 1)).toBe(true);
    const dates = r.messages.map((m) => m.date ?? "");
    expect([...dates].sort().reverse()).toEqual(dates);
    expect(r.cursor).toBeNull();
    expect(r.failures).toEqual([]);
  });

  it("applies the filters", async () => {
    expect((await search("", { unread: true })).messages.every((m) => !m.seen)).toBe(true);
    expect((await search("", { hasAttachments: true })).messages.every((m) => m.hasAttachments)).toBe(true);
    const from = await search("", { from: "turing" });
    expect(from.messages.length).toBeGreaterThan(0);
    expect(from.messages.every((m) => m.from.some((a) => (a.name + a.email).toLowerCase().includes("turing")))).toBe(true);
    const future = await search("", { since: "2999-01-01" });
    expect(future.messages).toEqual([]);
  });

  it("the all-folders scope reaches more folders than the inbox scope", async () => {
    const inboxes = await search("in Archive");
    const all = await search("in Archive", {}, "all");
    expect(all.messages.some((m) => m.folder !== "INBOX")).toBe(true);
    expect(inboxes.messages).toEqual([]);
    expect(all.messages.length).toBeGreaterThan(0);
    expect(all.messages.every((m) => !["Trash", "Junk"].includes(m.folder ?? ""))).toBe(true);
  });

  it("rejects an empty search", async () => {
    await expect(search("  ")).rejects.toMatchObject({ kind: "invalid", detail: "search_empty" });
  });
});
