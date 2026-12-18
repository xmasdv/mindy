import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { mail } from "#lib/store.svelte";
import { raw, resetStore, typedError } from "#lib/test-support";
import type { Account, ConversationRow, MessagePage } from "#lib/types";
import { getListErrorMeta } from "./list";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = (id: string): Account => ({
  id,
  displayName: id,
  email: `${id}@example.com`,
  username: id,
  imap: { host: "imap.example.com", port: 993, security: "tls" },
  smtp: { host: "smtp.example.com", port: 465, security: "tls" },
  auth: "password",
});

const serverPage = (messages: ReturnType<typeof raw>[], total = messages.length): MessagePage => ({
  folder: "INBOX",
  total,
  page: 0,
  pageSize: 50,
  uidValidity: 1,
  messages,
});

const conversationRow = (uid: number, subject: string): ConversationRow => {
  const { to: _to, size: _size, hasAttachments: _has, ...latest } = raw(uid, { subject });
  return {
    key: { kind: "single", uid },
    source: "single",
    latest,
    count: 2,
    unread: true,
    members: [{ accountId: "a", folder: "INBOX", uidValidity: 1, uid }],
    complete: true,
  };
};

beforeEach(() => {
  vi.restoreAllMocks();
  resetStore(mail);
  vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
  vi.spyOn(api, "folderStatus").mockResolvedValue([]);
  mail.accounts.items = [account("a")];
});

describe("S4 cache-first & non-destructive refresh errors", () => {
  it("keeps already-loaded live messages visible and sets syncError with error metadata on refresh failure", async () => {
    vi.spyOn(api, "listMessages")
      .mockResolvedValueOnce(serverPage([raw(1, { subject: "Loaded live" })]))
      .mockRejectedValueOnce(Object.assign(typedError("host_paused", "paused", "mail.example.com"), { retryAfter: 90 }));

    await mail.selectFolder("a", "INBOX");
    expect(mail.list.messages).toHaveLength(1);
    expect(mail.list.messages[0].state).toBe("live");
    expect(mail.list.listError).toBeNull();

    await mail.refresh();
    expect(mail.list.messages.map((m) => m.subject)).toEqual(["Loaded live"]);
    expect(mail.list.listError).toBeNull();
    expect(mail.list.syncError).toContain("mail.example.com");
    expect(getListErrorMeta(mail.list)).toEqual({ kind: "host_paused", retryAfter: 90 });
  });

  it("keeps already-loaded conversations visible and sets syncError on conversation-mode refresh failure", async () => {
    mail.prefs.conversations = true;
    vi.spyOn(api, "listConversations")
      .mockResolvedValueOnce({ rows: [conversationRow(10, "Thread one")], next: null })
      .mockRejectedValueOnce(Object.assign(typedError("host_paused", "paused", "mail.example.com"), { retryAfter: 60 }));

    await mail.selectFolder("a", "INBOX");
    expect(mail.list.conversationMode).toBe(true);
    expect(mail.list.messages.map((m) => m.subject)).toEqual(["Thread one"]);

    await mail.refresh();
    expect(mail.list.messages.map((m) => m.subject)).toEqual(["Thread one"]);
    expect(mail.list.listError).toBeNull();
    expect(mail.list.syncError).toContain("mail.example.com");
    expect(getListErrorMeta(mail.list)).toEqual({ kind: "host_paused", retryAfter: 60 });
  });

  it("keeps already-loaded live rows in unified All Inboxes when an account refresh fails", async () => {
    mail.accounts.items = [account("a"), account("b")];
    vi.spyOn(api, "listMessages")
      .mockResolvedValueOnce(serverPage([raw(1, { subject: "A live" })]))
      .mockResolvedValueOnce(serverPage([raw(2, { subject: "B live" })]))
      .mockRejectedValueOnce(Object.assign(typedError("host_paused", "paused", "mail.a.com"), { retryAfter: 45 }))
      .mockResolvedValueOnce(serverPage([raw(2, { subject: "B live" })]));

    await mail.selectUnified("all");
    expect(mail.list.messages.map((m) => m.subject)).toEqual(["B live", "A live"]);

    await mail.refresh();
    expect(mail.list.messages.map((m) => m.subject)).toEqual(["B live", "A live"]);
    expect(mail.list.messages.every((m) => m.state === "live")).toBe(true);
    expect(mail.list.unifiedFailures).toEqual([
      expect.objectContaining({ accountId: "a", kind: "host_paused", detail: "mail.a.com", retryAfter: 45 }),
    ]);
  });

  it("sets listError with error metadata when no messages are loaded yet", async () => {
    vi.spyOn(api, "listMessages").mockRejectedValueOnce(
      Object.assign(typedError("host_paused", "paused", "mail.example.com"), { retryAfter: 120 }),
    );

    await mail.selectFolder("a", "INBOX");
    expect(mail.list.messages).toHaveLength(0);
    expect(mail.list.syncError).toBeNull();
    expect(mail.list.listError).toContain("mail.example.com");
    expect(getListErrorMeta(mail.list)).toEqual({ kind: "host_paused", retryAfter: 120 });
  });

  it("never blanks unified All Inboxes rows when cachedMessages is non-empty on refresh failure", async () => {
    mail.accounts.items = [account("a"), account("b")];
    vi.spyOn(api, "cachedMessages").mockImplementation(async (id) =>
      id === "a"
        ? {
            uidValidity: 1,
            messages: [
              {
                uid: 1,
                from: [{ name: "Ada", email: "a@example.com" }],
                subject: "A live",
                date: "2026-12-18T10:00:00Z",
                seen: false,
                flagged: false,
                answered: false,
                preview: "cached",
                senderVerified: false,
              },
            ],
          }
        : null,
    );
    vi.spyOn(api, "listMessages")
      .mockResolvedValueOnce(serverPage([raw(1, { subject: "A live", hasAttachments: true })]))
      .mockResolvedValueOnce(serverPage([raw(2, { subject: "B live" })]))
      .mockRejectedValueOnce(Object.assign(typedError("host_paused", "paused", "mail.a.com"), { retryAfter: 45 }))
      .mockResolvedValueOnce(serverPage([raw(2, { subject: "B live" })]));

    await mail.selectUnified("all");
    await mail.refresh();

    const rowA = mail.list.messages.find((m) => m.subject === "A live");
    expect(rowA).toBeDefined();
    expect(rowA?.state).toBe("display");
    expect(mail.list.unifiedFailures).toEqual([
      expect.objectContaining({ accountId: "a", kind: "host_paused", detail: "mail.a.com", retryAfter: 45 }),
    ]);
  });
});
