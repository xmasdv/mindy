import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { AUTOSAVE_DELAY_MS, createAutosave, createDraftBinding, discardDraft, resumedDraft, saveBeforeClose, validRecipients } from "./drafts";
import { mail } from "./store.svelte";
import type { DraftDetail, DraftRef, Folder, FolderRole, MessageDetail } from "./types";
import { live, resetStore, typedError } from "./test-support";

describe("draft autosave", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("debounces edits into one save after the pause", async () => {
    const save = vi.fn(async () => {});
    const autosave = createAutosave(save, 4000, () => {});
    autosave.touch();
    await vi.advanceTimersByTimeAsync(3000);
    autosave.touch();
    await vi.advanceTimersByTimeAsync(3000);
    expect(save).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1000);
    expect(save).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(20000);
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("never runs two saves at once and saves later edits afterwards", async () => {
    let release!: () => void;
    let active = 0;
    let peak = 0;
    const save = vi.fn(async () => {
      active++;
      peak = Math.max(peak, active);
      await new Promise<void>((r) => (release = r));
      active--;
    });
    const autosave = createAutosave(save, 1000, () => {});
    autosave.touch();
    await vi.advanceTimersByTimeAsync(1000);
    autosave.touch(); // edit during the save
    await vi.advanceTimersByTimeAsync(5000);
    expect(save).toHaveBeenCalledTimes(1);
    release();
    await vi.advanceTimersByTimeAsync(1000);
    expect(save).toHaveBeenCalledTimes(2);
    release();
    await vi.advanceTimersByTimeAsync(0);
    expect(peak).toBe(1);
  });

  it("does not retry a failed save by itself; the next edit tries again", async () => {
    const errors: unknown[] = [];
    const save = vi.fn().mockRejectedValueOnce(new Error("no Drafts folder")).mockResolvedValue(undefined);
    const autosave = createAutosave(save, 1000, (e) => errors.push(e));
    autosave.touch();
    await vi.advanceTimersByTimeAsync(60000);
    expect(save).toHaveBeenCalledTimes(1);
    expect(errors).toHaveLength(1);
    autosave.touch();
    await vi.advanceTimersByTimeAsync(1000);
    expect(save).toHaveBeenCalledTimes(2);
  });

  it("flush saves pending edits at once and waits for them", async () => {
    const save = vi.fn(async () => {});
    const autosave = createAutosave(save, AUTOSAVE_DELAY_MS, () => {});
    autosave.touch();
    await autosave.flush();
    expect(save).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(AUTOSAVE_DELAY_MS * 2);
    expect(save).toHaveBeenCalledTimes(1);
    await autosave.flush(); // nothing pending
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("stop cancels pending saves, settle waits only for the one in flight, start re-enables", async () => {
    let release!: () => void;
    const save = vi.fn(() => new Promise<void>((r) => (release = r)));
    const autosave = createAutosave(save, 1000, () => {});
    autosave.touch();
    await vi.advanceTimersByTimeAsync(1000);
    let settled = false;
    const wait = autosave.settle().then(() => (settled = true));
    await vi.advanceTimersByTimeAsync(10);
    expect(settled).toBe(false);
    release();
    await wait;
    autosave.touch();
    autosave.stop();
    await vi.advanceTimersByTimeAsync(5000);
    expect(save).toHaveBeenCalledTimes(1);
    autosave.touch();
    expect(save).toHaveBeenCalledTimes(1);
    autosave.start();
    autosave.touch();
    await vi.advanceTimersByTimeAsync(1000);
    expect(save).toHaveBeenCalledTimes(2);
  });
});

describe("draft contents", () => {
  it("sends only parseable recipients to the server draft", () => {
    expect(validRecipients('ana@example.com, bob@, "Doe, Jane" <jane@example.com>')).toEqual([
      "ana@example.com",
      '"Doe, Jane" <jane@example.com>',
    ]);
    expect(validRecipients("")).toEqual([]);
  });

  const ref: DraftRef = { accountId: "acc", folder: "Drafts", uid: 9, uidValidity: 3 };
  const message: MessageDetail = {
    ...ref, subject: "Plan", from: [], to: [{ name: "Bob", email: "bob@example.com" }],
    cc: [{ name: null, email: "c@example.com" }], replyTo: [], date: null, messageId: "m@x", references: ["r@x"],
    html: "<p>Hi</p>", text: "Hi", remoteImages: "none",
    attachments: [{ index: 0, filename: "a.pdf", contentType: "application/pdf", size: 10 }],
  };
  const detail: DraftDetail = { draft: ref, message, bcc: [{ name: null, email: "h@example.com" }], inReplyTo: "o@x", identityId: "alias-1" };

  it("resumes recipients, subject, HTML, identity and attachments from the draft", () => {
    const draft = resumedDraft("acc", detail);
    expect(draft).toMatchObject({
      mode: "new", accountId: "acc", to: "Bob <bob@example.com>", cc: "c@example.com", bcc: "h@example.com",
      subject: "Plan", inReplyTo: "o@x", references: ["r@x"], quote: "",
      resume: { draft: ref, html: "<p>Hi</p>", identityId: "alias-1", remoteImages: "none" },
      forward: { ref, attachments: [{ index: 0, filename: "a.pdf", size: 10 }] },
    });
    expect(resumedDraft("acc", { ...detail, message: { ...message, attachments: [] } }).forward).toBeNull();
  });
});

describe("opening from Drafts", () => {
  const folder = (path: string, role: FolderRole | null): Folder => ({ path, name: path, delimiter: "/", role, selectable: true });
  beforeEach(() => {
    vi.restoreAllMocks();
    mail.composer.reset();
    mail.accounts.folders = { acc: [folder("INBOX", "inbox"), folder("Entwürfe", "drafts")] };
    mail.list.current = { accountId: "acc", folder: "Entwürfe" };
    resetStore(mail);
    mail.accounts.folders = { acc: [folder("INBOX", "inbox"), folder("Entwürfe", "drafts")] };
    mail.list.current = { accountId: "acc", folder: "Entwürfe" };
    mail.list.messages = [live("acc", "Entwürfe", 9, 3, { subject: "Plan", seen: true, size: 1 })];
  });

  it("resumes a message from the Drafts folder in the composer instead of the reader", async () => {
    const getDraft = vi.spyOn(api, "getDraft").mockResolvedValue({
      draft: { accountId: "acc", folder: "Entwürfe", uid: 9, uidValidity: 3 },
      message: { accountId: "acc", folder: "Entwürfe", uid: 9, uidValidity: 3, subject: "Plan", from: [], to: [], cc: [], replyTo: [], date: null, messageId: null, references: [], html: "<p>x</p>", text: "x", attachments: [], remoteImages: "none" },
      bcc: [], inReplyTo: null, identityId: null,
    });
    const getMessage = vi.spyOn(api, "getMessage");
    await mail.open(mail.list.messages[0].id);
    expect(getDraft).toHaveBeenCalledExactlyOnceWith({ accountId: "acc", folder: "Entwürfe", uid: 9, uidValidity: 3 }, false);
    expect(getMessage).not.toHaveBeenCalled();
    expect(mail.composer.draft?.resume?.draft).toEqual({ accountId: "acc", folder: "Entwürfe", uid: 9, uidValidity: 3 });
    expect(mail.composer.draft?.subject).toBe("Plan");
    expect(mail.reader.detail).toBeNull();
  });

  it("does not replace a message being written, and reports a failed open", async () => {
    const getDraft = vi.spyOn(api, "getDraft").mockRejectedValue(typedError("not_found"));
    await mail.resumeDraft({ accountId: "acc", folder: "Entwürfe", uid: 9, uidValidity: 3 });
    expect(mail.composer.draft).toBeNull();
    mail.composer.openModal({ mode: "new", accountId: "acc", to: "", cc: "", bcc: "", subject: "mine", quote: "", inReplyTo: null, references: [], forward: null });
    getDraft.mockClear();
    await mail.resumeDraft({ accountId: "acc", folder: "Entwürfe", uid: 9, uidValidity: 3 });
    expect(getDraft).not.toHaveBeenCalled();
    expect(mail.composer.draft?.subject).toBe("mine");
  });

  it("passes the draft UID to send so the backend removes it after delivery", async () => {
    const send = vi.spyOn(api, "sendMessage").mockResolvedValue({ answered: "none" });
    vi.spyOn(mail, "draftsChanged").mockResolvedValue();
    vi.spyOn(mail, "ensureRole").mockResolvedValue(true);
    const draft = { mode: "new" as const, accountId: "acc", to: "", cc: "", bcc: "", subject: "s", quote: "", inReplyTo: null, references: [], forward: null };
    const ref: DraftRef = { accountId: "acc", folder: "Drafts", uid: 9, uidValidity: 3 };
    await mail.send(draft, { to: ["a@example.com"], cc: [], bcc: [] }, { html: "<p>x</p>", text: "x", attachments: [], forward: null }, null, ref);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][0]).toMatchObject({ draft: { accountId: "acc", uid: 9, uidValidity: 3 } });
  });
});

describe("draft binding to an account", () => {
  const a7: DraftRef = { accountId: "A", folder: "Drafts", uid: 7, uidValidity: 1 };
  const b7: DraftRef = { accountId: "B", folder: "Drafts", uid: 7, uidValidity: 1 };

  it("only hands out the draft to the account that owns it", () => {
    const binding = createDraftBinding();
    binding.adopt(a7, binding.epoch);
    expect(binding.forAccount("A")).toEqual(a7);
    expect(binding.forAccount("B")).toBeNull();
  });

  it("switching A to B starts a new draft; B's UID 7 is never touched by discard, autosave or send", async () => {
    const binding = createDraftBinding();
    binding.adopt(a7, binding.epoch);
    binding.switchAccount("B");
    expect(binding.ref).toBeNull();
    const remove = vi.fn(async (_ref: DraftRef) => true);
    expect(await discardDraft(binding, "B", remove)).toBe("none");
    expect(remove).not.toHaveBeenCalled();
    // Autosave for B replaces nothing: there is no previous draft to hand the backend.
    expect(binding.forAccount("B")).toBeNull();
    // A save of B creates B's own draft; later actions use it, never A's.
    binding.adopt(b7, binding.epoch);
    expect(await discardDraft(binding, "B", remove)).toBe("deleted");
    expect(remove).toHaveBeenCalledExactlyOnceWith(b7);
  });

  it("ignores the result of a save that was in flight when the account changed", () => {
    const binding = createDraftBinding();
    const started = binding.epoch;
    binding.switchAccount("B");
    binding.switchAccount("A");
    binding.adopt(a7, started);
    expect(binding.ref).toBeNull();
  });

  it("reports a draft kept by the server and propagates a failed delete", async () => {
    const binding = createDraftBinding();
    binding.adopt(a7, binding.epoch);
    expect(await discardDraft(binding, "A", async () => false)).toBe("kept");
    await expect(discardDraft(binding, "A", async () => { throw new Error("refused"); })).rejects.toThrow("refused");
    expect(binding.ref).toEqual(a7);
  });
});

describe("closing while a save is in flight", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("saves again when the content changed A -> B -> A during the save, before closing", async () => {
    let content = "A";
    let saved: string | null = "A";
    const releases: (() => void)[] = [];
    const save = vi.fn(async () => {
      const snapshot = content;
      await new Promise<void>((r) => releases.push(r));
      saved = snapshot;
    });
    const autosave = createAutosave(save, 1000, () => {});
    content = "B";
    autosave.touch();
    await vi.advanceTimersByTimeAsync(1000); // save(B) is in flight
    content = "A"; // typed back; the editor sees no difference from the saved text
    let closed: boolean | undefined;
    const closing = saveBeforeClose(autosave, () => content, () => saved).then((ok) => (closed = ok));
    await vi.advanceTimersByTimeAsync(10);
    expect(closed).toBeUndefined();
    releases[0](); // B reaches the server
    await vi.advanceTimersByTimeAsync(10);
    expect(saved).toBe("B");
    expect(closed).toBeUndefined(); // must not close while the server holds B
    expect(save).toHaveBeenCalledTimes(2);
    releases[1]();
    await closing;
    expect(saved).toBe("A");
    expect(closed).toBe(true);
  });

  it("reports failure and does not claim success when the final save fails", async () => {
    const content = "B";
    const save = vi.fn(async () => { throw new Error("no Drafts folder"); });
    const autosave = createAutosave(save, 1000, () => {});
    const ok = await saveBeforeClose(autosave, () => content, () => "A");
    expect(ok).toBe(false);
    expect(save).toHaveBeenCalledTimes(1);
    expect(autosave.failed).toBe(true);
  });

  it("closes at once when nothing changed", async () => {
    const save = vi.fn(async () => {});
    const autosave = createAutosave(save, 1000, () => {});
    expect(await saveBeforeClose(autosave, () => "A", () => "A")).toBe(true);
    expect(save).not.toHaveBeenCalled();
  });

  it("settle() resolves when the in-flight save rejects, even if onError throws", async () => {
    const save = vi.fn(async () => { throw new Error("IMAP down"); });
    const onError = vi.fn(() => { throw new Error("listener crashed"); });
    const autosave = createAutosave(save, 1000, onError);
    autosave.touch();
    const flushing = autosave.flush();
    await expect(autosave.settle()).resolves.toBeUndefined();
    await expect(flushing).resolves.toBeUndefined();
    expect(autosave.failed).toBe(true);
    expect(onError).toHaveBeenCalledOnce();
  });
});
