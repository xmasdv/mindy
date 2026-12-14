import { describe, expect, it, vi } from "vitest";
import { ComposeStore } from "./compose.svelte";
import { UiStore } from "./ui.svelte";
import { ReaderStore } from "./reader.svelte";
import { ListStore } from "./list.svelte";
import { SelectionStore } from "./selection.svelte";
import { AccountsStore } from "./accounts.svelte";
import { PrefsStore } from "./prefs.svelte";
import { cachedRow, live } from "../test-support";
import { emptyDraft } from "../format";
import { takeHandoff, type ComposeHandoff } from "../compose-handoff";
import { refKey, type Account, type MessageDetail, type MessageRef } from "../types";

const draft = (accountId: string, subject = "") => ({ ...emptyDraft(accountId), subject });

describe("ComposeStore", () => {
  it("opens and closes the inline composer", () => {
    const c = new ComposeStore();
    c.openInline(draft("a", "Re"));
    expect(c.inlineOpen).toBe(true);
    c.close();
    expect(c.draft).toBeNull();
    expect(c.inlineOpen).toBe(false);
  });

  it("queues an unsent inline message behind an open inline composer and opens it when that one closes", () => {
    const c = new ComposeStore();
    c.openInline(draft("a", "Open"));
    const handoff = { draftKey: "k" } as unknown as ComposeHandoff;
    expect(c.restoreUnsent({ draft: draft("a", "Unsent"), handoff, inline: true }, () => true)).toBe(false);
    expect(c.queue).toHaveLength(1);
    c.close(() => true);
    expect(c.draft?.subject).toBe("Unsent");
    expect(c.inlineOpen).toBe(true);
    expect(c.queue).toHaveLength(0);
    expect(takeHandoff()).toBe(handoff);
  });

  it("opens a non-inline unsent message in a window without queueing behind an open inline composer", () => {
    const c = new ComposeStore();
    c.openInline(draft("a", "Open"));
    const handoff = { draftKey: "k" } as unknown as ComposeHandoff;
    const openInWindow = vi.fn();
    expect(c.restoreUnsent({ draft: draft("a", "Window"), handoff, inline: false }, () => true, openInWindow)).toBe(true);
    expect(openInWindow).toHaveBeenCalledOnce();
    expect(c.queue).toHaveLength(0);
    expect(c.draft?.subject).toBe("Open");
  });

  it("discards only a composer writing from the removed account", () => {
    const c = new ComposeStore();
    c.openInline(draft("a"));
    c.discardFor("b");
    expect(c.draft).not.toBeNull();
    c.discardFor("a");
    expect(c.draft).toBeNull();
    expect(c.inlineOpen).toBe(false);
  });

  it("asks the registered inline composer to close, and allows moving on when there is none", async () => {
    const c = new ComposeStore();
    expect(await c.closeInline()).toBe(true);
    const closer = vi.fn(async () => false);
    c.setInlineCloser(closer);
    expect(await c.closeInline()).toBe(false);
    expect(closer).toHaveBeenCalledOnce();
  });
});

describe("UiStore", () => {
  it("closes the row menu and the delete prompt when one of their rows leaves the list", () => {
    const ui = new UiStore();
    ui.menu = { at: null, rows: ["r1", "r2"] };
    ui.pending = { groups: [{ keys: ["r3"] }], moved: 0 } as unknown as UiStore["pending"];
    ui.dropMissingRows(new Set(["r1", "r2", "r3"]));
    expect(ui.menu).not.toBeNull();
    expect(ui.pending).not.toBeNull();
    ui.dropMissingRows(new Set(["r1"]));
    expect(ui.menu).toBeNull();
    expect(ui.pending).toBeNull();
  });

  it("answers a pending role question as cancelled when another special-folders dialog opens", () => {
    const ui = new UiStore();
    const resolve = vi.fn();
    ui.openSpecialDialog({ accountId: "a", focus: "sent", asking: true, resolve });
    ui.openSpecialDialog({ accountId: "a", focus: null, asking: false, resolve: null });
    expect(resolve).toHaveBeenCalledWith(false);
    expect(ui.specialDialog?.asking).toBe(false);
    ui.closeSpecialDialog(true);
    expect(ui.specialDialog).toBeNull();
  });
});

describe("ReaderStore", () => {
  const ref = (uid: number, folder = "INBOX", accountId = "a"): MessageRef => ({ accountId, folder, uidValidity: 1, uid });
  const detail = (r: MessageRef) => ({ ...r, subject: `m${r.uid}` }) as unknown as MessageDetail;

  it("close cancels a pending read, supersedes loads in flight and clears what is shown", () => {
    vi.useFakeTimers();
    try {
      const r = new ReaderStore();
      const read = vi.fn();
      r.openKey = "row";
      r.openRef = ref(1);
      r.detail = detail(ref(1));
      r.detailError = "boom";
      r.detailLoading = true;
      r.readTimer = setTimeout(read, 1000) as unknown as typeof r.readTimer;
      const token = r.detailToken;
      r.close();
      expect(r.openKey).toBeNull();
      expect(r.openRef).toBeNull();
      expect(r.detail).toBeNull();
      expect(r.detailError).toBeNull();
      expect(r.detailLoading).toBe(false);
      expect(r.detailToken).toBe(token + 1);
      vi.advanceTimersByTime(2000);
      expect(read).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("caches a body under its own ref and forgets only the refs it is asked to", () => {
    const r = new ReaderStore();
    r.cacheDetail(detail(ref(1)));
    r.cacheDetail(detail(ref(2)));
    r.cacheDetail(detail(ref(3, "Archive")));
    expect(r.detailCache.get(refKey(ref(1)))?.subject).toBe("m1");
    r.dropDetails([ref(1)]);
    expect([...r.detailCache.keys()].sort()).toEqual([refKey(ref(2)), refKey(ref(3, "Archive"))].sort());
  });

  it("drops the cached bodies a predicate selects and clears them all on request", () => {
    const r = new ReaderStore();
    r.cacheDetail(detail(ref(1)));
    r.cacheDetail(detail(ref(2, "Archive")));
    r.cacheDetail(detail(ref(3, "INBOX", "b")));
    r.dropDetailsWhere((m) => m.folder === "INBOX" && m.accountId === "a");
    expect([...r.detailCache.keys()]).toEqual([refKey(ref(2, "Archive")), refKey(ref(3, "INBOX", "b"))]);
    r.clearCache();
    expect(r.detailCache.size).toBe(0);
  });
});

describe("ListStore", () => {
  it("bumps listRevision on a replacement only, and listToken on a load start only", () => {
    const l = new ListStore();
    const revision = l.listRevision;
    const token = l.listToken;
    l.startLoad();
    expect(l.listRevision).toBe(revision);
    expect(l.listToken).toBe(token + 1);
    l.replace([live("a", "INBOX", 1)]);
    expect(l.listRevision).toBe(revision + 1);
    expect(l.listToken).toBe(token + 1);
  });

  it("makes every earlier load token stale when a later load starts", () => {
    const l = new ListStore();
    const first = l.startLoad();
    const second = l.startLoad();
    expect(first).not.toBe(l.listToken);
    expect(second).toBe(l.listToken);
  });

  it("navigation cancels every load in flight and bumps viewEpoch, which a plain load does not", () => {
    const l = new ListStore();
    const epoch = l.viewEpoch;
    const token = l.startLoad();
    expect(l.viewEpoch).toBe(epoch);
    l.navigate();
    expect(l.viewEpoch).toBe(epoch + 1);
    expect(l.listToken).toBe(token + 1);
  });

  it("finds a loaded row by id, and nothing for an unknown or null id", () => {
    const l = new ListStore();
    const [a, b] = [live("a", "INBOX", 1), live("a", "INBOX", 2)];
    l.replace([a, b]);
    expect(l.find(b.id)?.id).toBe(b.id);
    expect(l.find("missing")).toBeUndefined();
    expect(l.find(null)).toBeUndefined();
  });

  it("has more by total in a folder, by cursor in a unified view, and never during a search or over display rows", () => {
    const l = new ListStore();
    l.total = 3;
    l.replace([live("a", "INBOX", 1), live("a", "INBOX", 2)]);
    expect(l.hasMore).toBe(true);
    l.replace([live("a", "INBOX", 1), live("a", "INBOX", 2), live("a", "INBOX", 3)]);
    expect(l.hasMore).toBe(false);
    l.searchActive = true;
    l.total = 9;
    expect(l.hasMore).toBe(false);
    l.searchActive = false;
    l.replace([cachedRow("a", "INBOX", 1)]);
    expect(l.displayOnly).toBe(true);
    expect(l.hasMore).toBe(false);
    l.unified = true;
    l.unifiedCursor = null;
    expect(l.hasMore).toBe(false);
    l.unifiedCursor = { next: 1 } as never;
    expect(l.hasMore).toBe(true);
  });

  it("is syncing while the list on screen waits for the server, and not while searching", () => {
    const l = new ListStore();
    l.replace([live("a", "INBOX", 1)]);
    l.listLoading = true;
    expect(l.syncing).toBe(true);
    l.searchActive = true;
    expect(l.syncing).toBe(false);
  });
});

describe("SelectionStore", () => {
  it("replace takes a new set; retain keeps the set when nothing goes and replaces it when something does", () => {
    const list = new ListStore();
    const reader = new ReaderStore();
    const s = new SelectionStore(list, reader);
    s.replace(["a", "b"]);
    const before = s.selected;
    s.retain(() => true);
    expect(s.selected).toBe(before);
    s.retain((id) => id === "a");
    expect([...s.selected]).toEqual(["a"]);
    expect(s.selected).not.toBe(before);
  });

  it("filters the visible rows by the quick filter and keeps only keptOpenKey when it matches reader.openKey", () => {
    const list = new ListStore();
    const reader = new ReaderStore();
    const s = new SelectionStore(list, reader);
    const unread = live("a", "INBOX", 1);
    const read = live("a", "INBOX", 2, 1, { seen: true });
    list.replace([unread, read]);
    s.quickFilter = "unread";
    expect(s.visibleMessages.map((m) => m.id)).toEqual([unread.id]);
    reader.openKey = read.id;
    expect(s.visibleMessages.map((m) => m.id)).toEqual([unread.id]);
    s.keptOpenKey = read.id;
    expect(s.visibleMessages.map((m) => m.id)).toEqual([unread.id, read.id]);
    expect(s.visibleIndex.get(read.id)).toBe(1);
    reader.close();
    expect(s.visibleMessages.map((m) => m.id)).toEqual([unread.id]);
  });
});

describe("AccountsStore", () => {
  const account = (id: string) => ({ id, email: `${id}@example.test` }) as unknown as Account;

  it("removes an account and clears all seven per-account maps, leaving the other account's entries", () => {
    const accounts = new AccountsStore();
    accounts.items = [account("a"), account("b")];
    for (const id of ["a", "b"]) {
      accounts.folders[id] = [];
      accounts.foldersLoading[id] = true;
      accounts.foldersError[id] = "could not load";
      accounts.expanded[id] = true;
      accounts.status[id] = { INBOX: { unseen: 2 } } as never;
      accounts.watcherErrors[id] = "watcher failed";
      accounts.recipientMemory[id] = [];
    }

    accounts.remove("a");

    expect(accounts.items.map((a) => a.id)).toEqual(["b"]);
    expect(Object.keys(accounts.folders)).toEqual(["b"]);
    expect(Object.keys(accounts.foldersLoading)).toEqual(["b"]);
    expect(Object.keys(accounts.foldersError)).toEqual(["b"]);
    expect(Object.keys(accounts.expanded)).toEqual(["b"]);
    expect(Object.keys(accounts.status)).toEqual(["b"]);
    expect(Object.keys(accounts.watcherErrors)).toEqual(["b"]);
    expect(Object.keys(accounts.recipientMemory)).toEqual(["b"]);
  });

  it("finds an account by id and reads a folder of a loaded account, null for anything missing", () => {
    const accounts = new AccountsStore();
    accounts.items = [account("a")];
    accounts.folders.a = [{ path: "INBOX" } as never];
    accounts.status.a = { INBOX: { unseen: 3 } } as never;
    expect(accounts.find("a")?.id).toBe("a");
    expect(accounts.find("missing")).toBeNull();
    expect(accounts.find(undefined)).toBeNull();
    expect(accounts.folder("a", "INBOX")?.path).toBe("INBOX");
    expect(accounts.folder("a", "Sent")).toBeNull();
    expect(accounts.unifiedUnseen).toBe(3);
    expect(accounts.unseenOf("a", "Sent")).toBe(0);
  });
});

describe("PrefsStore", () => {
  it("discards only the removed account's signature defaults", () => {
    const prefs = new PrefsStore();
    prefs.signatureDefaults = { a: "s1", b: "s2" };
    prefs.signatureReplyDefaults = { a: "s1", b: "s3" };
    prefs.discardAccount("a");
    expect(prefs.signatureDefaults).toEqual({ b: "s2" });
    expect(prefs.signatureReplyDefaults).toEqual({ b: "s3" });
  });
});
