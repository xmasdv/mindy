import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import { emptyDraft } from "../format";
import { ComposeStore } from "../stores/compose.svelte";
import { AccountsStore } from "../stores/accounts.svelte";
import { ListStore } from "../stores/list.svelte";
import { ReaderStore } from "../stores/reader.svelte";
import { UiStore } from "../stores/ui.svelte";
import { toasts } from "../toast.svelte";
import type { Account, DraftRef } from "../types";
import { resumeDraft, startCompose, type ComposeContext } from "./compose";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = { id: "acc-1", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;

function makeContext(): ComposeContext {
  const accounts = new AccountsStore();
  accounts.items = [account];
  return {
    accounts,
    composer: new ComposeStore(),
    list: new ListStore(),
    reader: new ReaderStore(),
    ui: new UiStore(),
    activeAccount: account,
    currentAccount: account,
    ensureRole: vi.fn().mockResolvedValue(true),
    open: vi.fn().mockResolvedValue(undefined),
    refresh: vi.fn().mockResolvedValue(undefined),
    refreshStatus: vi.fn().mockResolvedValue(undefined),
    draftsChanged: vi.fn().mockResolvedValue(undefined),
    resumeDraft: vi.fn().mockResolvedValue(undefined),
  };
}

describe("startCompose multi-window", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    toasts.items.splice(0);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("opens a modal composer when no composer is open", () => {
    const ctx = makeContext();
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-1");

    startCompose(ctx, "new");

    expect(ctx.composer.draft).not.toBeNull();
    expect(ctx.composer.inline).toBe(false);
    expect(openWindow).not.toHaveBeenCalled();
  });

  it("opens a separate compose window when a composer is already open", () => {
    const ctx = makeContext();
    ctx.composer.openModal(emptyDraft(account.id));
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-1");

    startCompose(ctx, "new");

    expect(openWindow).toHaveBeenCalledWith(account.id);
    expect(ctx.composer.draft).not.toBeNull();
  });

  it("keeps replies/forwards unchanged when a composer is already open", () => {
    const ctx = makeContext();
    ctx.composer.openModal(emptyDraft(account.id));
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-1");

    startCompose(ctx, "reply");

    expect(openWindow).not.toHaveBeenCalled();
  });
});

describe("resumeDraft across compose windows", () => {
  it("focuses the compose window instead of opening a duplicate when the draft is already being edited there", async () => {
    const ctx = makeContext();
    const draft: DraftRef = { accountId: "acc-1", folder: "Drafts", uid: 42, uidValidity: 1 };
    const getDraft = vi.spyOn(api, "getDraft");
    const focusWindow = vi.spyOn(api, "focusComposeWindow").mockResolvedValue(true);

    const { setComposeWindowDraft, clearComposeWindows } = await import("../compose-windows");
    clearComposeWindows();
    setComposeWindowDraft("compose-7", draft);

    await resumeDraft(ctx, draft);

    expect(focusWindow).toHaveBeenCalledWith("compose-7");
    expect(getDraft).not.toHaveBeenCalled();
    expect(ctx.composer.draft).toBeNull();
    clearComposeWindows();
  });

  it("recovers from a stale draft registry entry when focusComposeWindow returns false and opens the draft in main", async () => {
    const ctx = makeContext();
    const draft: DraftRef = { accountId: "acc-1", folder: "Drafts", uid: 43, uidValidity: 1 };
    const getDraft = vi.spyOn(api, "getDraft").mockResolvedValue({
      draft,
      identityId: null,
      bcc: [],
      inReplyTo: null,
      message: {
        accountId: "acc-1",
        folder: "Drafts",
        uid: 43,
        uidValidity: 1,
        from: [],
        to: [{ name: "", address: "bob@example.com" }],
        cc: [],
        replyTo: [],
        subject: "Recovered draft",
        date: "",
        html: "<p>Body</p>",
        text: "Body",
        attachments: [],
        references: [],
        remoteImages: "none",
        seen: true,
        flagged: false,
        answered: false,
        forwarded: false,
      },
    } as never);
    const focusWindow = vi.spyOn(api, "focusComposeWindow").mockResolvedValue(false);

    const { setComposeWindowDraft, findWindowEditingDraft, clearComposeWindows } = await import("../compose-windows");
    clearComposeWindows();
    setComposeWindowDraft("compose-stale", draft);

    await resumeDraft(ctx, draft);

    expect(focusWindow).toHaveBeenCalledWith("compose-stale");
    expect(findWindowEditingDraft(draft)).toBeNull();
    expect(getDraft).toHaveBeenCalledWith(draft, false);
    expect(ctx.composer.draft?.subject).toBe("Recovered draft");
    clearComposeWindows();
  });
});
