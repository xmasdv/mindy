import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLocale } from "#lib/locale.svelte";
import { api } from "#lib/api";
import { mail } from "#lib/store.svelte";
import { live, raw, ref, resetStore } from "#lib/test-support";
import type { Account, ConversationRow, Folder } from "#lib/types";
import {
  actionScopeText,
  conversationScopeCount,
  conversationToListRow,
  expandConversationRefs,
  hasGroupedConversation,
  threadKeyId,
} from "./conversations";

function makeConvRow(overrides: Partial<ConversationRow> = {}): ConversationRow {
  return {
    key: { kind: "server", root: "root-1@example.com" },
    source: "threadrefs",
    latest: {
      uid: 20,
      from: [{ name: "Grace Hopper", email: "grace@navy.example" }],
      subject: "Re: Compiler meeting",
      date: "2026-10-02T10:00:00Z",
      seen: true,
      flagged: false,
      answered: false,
      preview: "Sounds good to me",
      senderVerified: true,
    },
    to: [],
    hasAttachments: false,
    count: 3,
    unread: true,
    members: [ref("acc", "INBOX", 20, 5), ref("acc", "INBOX", 15, 5), ref("acc", "INBOX", 10, 5)],
    complete: true,
    ...overrides,
  };
}

const folder = { accountId: "acc", folder: "INBOX", uidValidity: 5 };

beforeEach(() => {
  setLocale("en");
  resetStore(mail);
  mail.accounts.items = [{ id: "acc", email: "ada@example.com", displayName: "Ada" } as Account];
  mail.accounts.folders = {
    acc: [
      { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
      { path: "Archive", name: "Archive", delimiter: "/", role: "archive", selectable: true },
      { path: "Junk", name: "Junk", delimiter: "/", role: "junk", selectable: true },
      { path: "Trash", name: "Trash", delimiter: "/", role: "trash", selectable: true },
      { path: "Work", name: "Work", delimiter: "/", role: null, selectable: true },
    ] satisfies Folder[],
  };
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("conversation helpers", () => {
  it("formats stable threadKeyId values for every ThreadKey variant", () => {
    expect(threadKeyId({ kind: "gmail", threadId: "12345" })).toBe("gmail:12345");
    expect(threadKeyId({ kind: "server", root: "abc@example.com" })).toBe("server:abc@example.com");
    expect(threadKeyId({ kind: "single", uid: 42 })).toBe("single:42");
  });

  it("marks the converted LiveRow unread when any conversation member is unread", () => {
    const conv = makeConvRow({ unread: true });
    // Latest message is seen, but an earlier member is unread -> row.seen must be false.
    expect(conv.latest.seen).toBe(true);
    const row = conversationToListRow(conv, folder);
    expect(row.state).toBe("live");
    expect(row.seen).toBe(false);
    expect(row.ref).toEqual(ref("acc", "INBOX", 20, 5));
    expect(row.conversation).toEqual({
      key: conv.key,
      source: conv.source,
      count: 3,
      members: conv.members,
      complete: true,
    });

    const allRead = conversationToListRow(makeConvRow({ unread: false }), folder);
    expect(allRead.seen).toBe(true);
  });

  it("carries recipients (to) and hasAttachments from ConversationRow onto the converted LiveRow", () => {
    const conv = makeConvRow({
      to: [{ name: "Ada Lovelace", email: "ada@example.com" }],
      hasAttachments: true,
    });
    const row = conversationToListRow(conv, folder);
    expect(row.to).toEqual([{ name: "Ada Lovelace", email: "ada@example.com" }]);
    expect(row.hasAttachments).toBe(true);
  });

  it("expands conversation rows into deduped member refs and sums scope counts", () => {
    const grouped = conversationToListRow(makeConvRow(), folder);
    const single = live("acc", "INBOX", 30, 5);
    const dup = live("acc", "INBOX", 15, 5);

    const expanded = expandConversationRefs([grouped, single, dup]);
    expect(expanded).toEqual([
      ref("acc", "INBOX", 20, 5),
      ref("acc", "INBOX", 15, 5),
      ref("acc", "INBOX", 10, 5),
      ref("acc", "INBOX", 30, 5),
    ]);
    expect(conversationScopeCount([grouped, single])).toBe(4);
    expect(hasGroupedConversation([grouped, single])).toBe(true);
    expect(hasGroupedConversation([single])).toBe(false);
  });

  it("formats action scope text naming the folder for singular and plural counts", () => {
    expect(actionScopeText(1, "Inbox")).toBe("Applies to 1 message in Inbox");
    expect(actionScopeText(4, "Inbox")).toBe("Applies to 4 messages in Inbox");
    setLocale("es-419");
    expect(actionScopeText(1, "Recibidos")).toBe("Se aplica a 1 mensaje en Recibidos");
    expect(actionScopeText(4, "Recibidos")).toBe("Se aplica a 4 mensajes en Recibidos");
  });
});

describe("conversation mode list loading and actions", () => {
  it("preserves exact listMessages flow when conversations pref is off", async () => {
    const listMessages = vi.spyOn(api, "listMessages").mockResolvedValue({
      folder: "INBOX",
      total: 1,
      page: 0,
      pageSize: 50,
      uidValidity: 5,
      messages: [raw(99, { subject: "Plain message", seen: true })],
    });
    const listConversations = vi.spyOn(api, "listConversations");

    mail.prefs.conversations = false;
    mail.list.current = { accountId: "acc", folder: "INBOX" };
    await mail.loadList();

    expect(listMessages).toHaveBeenCalledTimes(1);
    expect(listConversations).not.toHaveBeenCalled();
    expect(mail.list.conversationMode).toBe(false);
    expect(mail.list.messages).toHaveLength(1);
    expect(mail.list.messages[0].state === "live" && mail.list.messages[0].conversation).toBeUndefined();
  });

  it("loads paginated conversations via listConversations when conversations pref is on", async () => {
    const cursor = { date: "2026-10-02T10:00:00Z", uid: 20, key: { kind: "server" as const, root: "root-1@example.com" } };
    const listConversations = vi
      .spyOn(api, "listConversations")
      .mockResolvedValueOnce({ rows: [makeConvRow()], next: cursor })
      .mockResolvedValueOnce({
        rows: [
          makeConvRow({
            key: { kind: "single", uid: 5 },
            source: "single",
            latest: { ...makeConvRow().latest, uid: 5, subject: "Older single" },
            count: 1,
            unread: false,
            members: [ref("acc", "INBOX", 5, 5)],
          }),
        ],
        next: null,
      });
    const listMessages = vi.spyOn(api, "listMessages");

    mail.prefs.conversations = true;
    mail.list.current = { accountId: "acc", folder: "INBOX" };
    await mail.loadList();

    expect(listConversations).toHaveBeenCalledWith("acc", "INBOX", null, 50);
    expect(listMessages).not.toHaveBeenCalled();
    expect(mail.list.conversationMode).toBe(true);
    expect(mail.list.hasMore).toBe(true);
    expect(mail.list.messages).toHaveLength(1);

    await mail.loadMore();
    expect(listConversations).toHaveBeenCalledWith("acc", "INBOX", cursor, 50);
    expect(mail.list.hasMore).toBe(false);
    expect(mail.list.messages).toHaveLength(2);
  });

  it("routes grouped conversation actions through api.conversationAction with all member refs", async () => {
    const convAction = vi.spyOn(api, "conversationAction").mockResolvedValue({
      applied: 3,
      folder,
    });
    const setFlag = vi.spyOn(api, "setFlag").mockResolvedValue(null);
    const moveMessages = vi.spyOn(api, "moveMessages").mockResolvedValue(null);
    const deleteMessages = vi.spyOn(api, "deleteMessages").mockResolvedValue("trashed");
    const reportSpam = vi.spyOn(api, "reportSpam").mockResolvedValue(null);
    vi.spyOn(api, "folderStatus").mockResolvedValue([]);

    const grouped = conversationToListRow(makeConvRow(), folder);
    const single = live("acc", "INBOX", 99, 5);
    mail.list.current = { accountId: "acc", folder: "INBOX" };
    mail.list.replace([grouped, single]);

    // Single row keeps existing non-conversation APIs
    await mail.setSeen([single.id], true);
    expect(setFlag).toHaveBeenCalledWith([ref("acc", "INBOX", 99, 5)], "seen", true);
    expect(convAction).not.toHaveBeenCalled();

    // Grouped row uses conversationAction with all 3 member refs
    await mail.setSeen([grouped.id], true);
    expect(convAction).toHaveBeenLastCalledWith(grouped.conversation!.members, "markRead");

    await mail.setFlagged([grouped.id], true);
    expect(convAction).toHaveBeenLastCalledWith(grouped.conversation!.members, "flag");

    await mail.moveSelected("acc", "Work", [grouped.id]);
    expect(convAction).toHaveBeenLastCalledWith(grouped.conversation!.members, "move", "Work");
    expect(moveMessages).not.toHaveBeenCalled();

    // Re-add grouped row to test archive, junk, delete
    mail.list.replace([grouped]);
    await mail.moveToSpecial("archive", [grouped.id]);
    expect(convAction).toHaveBeenLastCalledWith(grouped.conversation!.members, "archive");

    mail.list.replace([grouped]);
    await mail.reportSpam(true, [grouped.id]);
    expect(convAction).toHaveBeenLastCalledWith(grouped.conversation!.members, "junk");
    expect(reportSpam).not.toHaveBeenCalled();

    mail.list.replace([grouped]);
    await mail.requestDelete([grouped.id]);
    expect(convAction).toHaveBeenLastCalledWith(grouped.conversation!.members, "delete", null, false);
    expect(deleteMessages).not.toHaveBeenCalled();
  });
});
