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
import { composeTo, resumeDraft, startCompose, type ComposeContext } from "./compose";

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

  it("opens a compose window even when no composer is open", () => {
    const ctx = makeContext();
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-1");

    startCompose(ctx, "new");

    expect(openWindow).toHaveBeenCalledWith(account.id);
    expect(ctx.composer.draft).toBeNull();
  });

  it("opens a separate compose window when an inline composer is already open", () => {
    const ctx = makeContext();
    ctx.composer.openInline(emptyDraft(account.id));
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-1");

    startCompose(ctx, "new");

    expect(openWindow).toHaveBeenCalledWith(account.id);
    expect(ctx.composer.draft).not.toBeNull();
  });

  it("keeps replies/forwards unchanged when an inline composer is already open", () => {
    const ctx = makeContext();
    ctx.composer.openInline(emptyDraft(account.id));
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-1");

    startCompose(ctx, "reply");

    expect(openWindow).not.toHaveBeenCalled();
  });
});

describe("resumeDraft across compose windows", () => {
  it("opens a compose window immediately with draft coordinates without fetching in main", async () => {
    const ctx = makeContext();
    const draft: DraftRef = { accountId: "acc-1", folder: "Drafts", uid: 41, uidValidity: 1 };
    const getDraft = vi.spyOn(api, "getDraft");
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-4");
    const { findWindowEditingDraft, clearComposeWindows } = await import("../compose-windows");
    clearComposeWindows();

    await resumeDraft(ctx, draft);

    expect(openWindow).toHaveBeenCalledWith("acc-1", { draftFolder: "Drafts", draftUid: 41, draftUidValidity: 1 });
    expect(getDraft).not.toHaveBeenCalled();
    expect(ctx.composer.draft).toBeNull();
    expect(findWindowEditingDraft(draft)).toBe("compose-4");
    clearComposeWindows();
  });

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

  it("recovers from a stale draft registry entry when focusComposeWindow returns false and opens a new compose window", async () => {
    const ctx = makeContext();
    const draft: DraftRef = { accountId: "acc-1", folder: "Drafts", uid: 43, uidValidity: 1 };
    const getDraft = vi.spyOn(api, "getDraft");
    const focusWindow = vi.spyOn(api, "focusComposeWindow").mockResolvedValue(false);
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-8");

    const { setComposeWindowDraft, findWindowEditingDraft, clearComposeWindows } = await import("../compose-windows");
    clearComposeWindows();
    setComposeWindowDraft("compose-stale", draft);

    await resumeDraft(ctx, draft);

    expect(focusWindow).toHaveBeenCalledWith("compose-stale");
    expect(openWindow).toHaveBeenCalledWith("acc-1", { draftFolder: "Drafts", draftUid: 43, draftUidValidity: 1 });
    expect(findWindowEditingDraft(draft)).toBe("compose-8");
    expect(getDraft).not.toHaveBeenCalled();
    clearComposeWindows();
  });
});

describe("composeTo", () => {
  it("opens a standalone compose window pre-addressed to the recipient without touching inlineOpen", async () => {
    const ctx = makeContext();
    const composeWindows = await import("../compose-windows");
    const handoff = vi.spyOn(composeWindows, "openComposeWithHandoff").mockResolvedValue("compose-9");

    composeTo(ctx, { name: "Liliana Sanchez", email: "liliana@dvdistribuidora.com.ar" });

    expect(handoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({
        accountId: "acc-1",
        mode: "new",
        to: "Liliana Sanchez <liliana@dvdistribuidora.com.ar>",
      }),
      handoff: null,
    });
    expect(ctx.composer.inlineOpen).toBe(false);
    expect(ctx.composer.draft).toBeNull();
  });
});
