import { describe, expect, it, vi } from "vitest";
import { ComposeStore } from "./compose.svelte";
import { UiStore } from "./ui.svelte";
import { emptyDraft } from "../format";
import { takeHandoff, type ComposeHandoff } from "../compose-handoff";

const draft = (accountId: string, subject = "") => ({ ...emptyDraft(accountId), subject });

describe("ComposeStore", () => {
  it("opens the modal or the inline composer and closes either", () => {
    const c = new ComposeStore();
    c.openInline(draft("a", "Re"));
    expect(c.inlineOpen).toBe(true);
    c.openModal(draft("a", "New"));
    expect(c.inline).toBe(false);
    expect(c.inlineOpen).toBe(false);
    c.close();
    expect(c.draft).toBeNull();
  });

  it("queues an unsent message behind the open composer and opens it when that one closes", () => {
    const c = new ComposeStore();
    c.openInline(draft("a", "Open"));
    const handoff = { draftKey: "k" } as unknown as ComposeHandoff;
    expect(c.restoreUnsent({ draft: draft("a", "Unsent"), handoff })).toBe(false);
    expect(c.queue).toHaveLength(1);
    c.close();
    expect(c.draft?.subject).toBe("Unsent");
    expect(c.inline).toBe(false);
    expect(c.queue).toHaveLength(0);
    expect(takeHandoff()).toBe(handoff);
  });

  it("discards only a composer writing from the removed account, inline flag included", () => {
    const c = new ComposeStore();
    c.openInline(draft("a"));
    c.discardFor("b");
    expect(c.draft).not.toBeNull();
    c.discardFor("a");
    expect(c.draft).toBeNull();
    expect(c.inline).toBe(false);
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
