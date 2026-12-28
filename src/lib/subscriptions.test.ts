import { describe, expect, it, vi, beforeEach } from "vitest";
import { mockInvoke } from "./mock";
import { api } from "./api";
import { mail } from "./store.svelte";
import { subscriptionsUi } from "./stores/subscriptions.svelte";
import type { BlockSenderResult, RuleList, SweepPreview, SweepResult } from "./types";

describe("subscriptions backend mock contract", () => {
  it("block_sender creates a single deduplicated Junk rule regardless of casing", async () => {
    const email = "newsletter-dedup@example.com";
    const first = (await mockInvoke("block_sender", {
      accountId: "demo-1",
      senderEmail: "Newsletter-Dedup@Example.COM",
    })) as BlockSenderResult;
    expect(first.created).toBe(true);
    expect(first.rule.conditions[0]).toEqual({
      field: "fromAddress",
      op: "equals",
      value: email,
    });
    expect(first.rule.actions).toEqual([{ type: "junk" }]);

    const second = (await mockInvoke("block_sender", {
      accountId: "demo-1",
      senderEmail: email,
    })) as BlockSenderResult;
    expect(second.created).toBe(false);
    expect(second.rule.id).toBe(first.rule.id);

    const list = (await mockInvoke("list_rules", { accountId: "demo-1" })) as RuleList;
    const matching = list.rules.filter(
      (r) => r.conditions[0]?.field === "fromAddress" && r.conditions[0]?.value === email,
    );
    expect(matching).toHaveLength(1);
  });

  it("sweep targets only the exact sender and respects keepLatest", async () => {
    // Pick an existing demo sender with at least 1 message in demo-1 INBOX
    const page = (await mockInvoke("list_messages", {
      accountId: "demo-1",
      folder: "INBOX",
      page: 0,
      pageSize: 50,
    })) as { messages: Array<{ uid: number; from: Array<{ email: string }> }> };
    expect(page.messages.length).toBeGreaterThan(1);

    const targetEmail = page.messages[0].from[0].email;
    const otherEmail = page.messages.find((m) => m.from[0]?.email !== targetEmail)?.from[0]?.email;
    expect(otherEmail).toBeTruthy();

    const preview = (await mockInvoke("sweep_sender_preview", {
      accountId: "demo-1",
      senderEmail: targetEmail,
      folderPath: "INBOX",
    })) as SweepPreview;
    expect(preview.totalCount).toBeGreaterThanOrEqual(1);
    expect(preview.messages.length).toBe(preview.totalCount);

    // Keep latest when there is 1 message -> affects 0 and keeps the message
    if (preview.totalCount === 1) {
      const keepRes = (await mockInvoke("sweep_sender_execute", {
        accountId: "demo-1",
        messages: preview.messages,
        action: { kind: "delete" },
        keepLatest: true,
      })) as SweepResult;
      expect(keepRes.affected).toBe(0);
      expect(keepRes.keptLatest).toBe(true);
    }

    // Delete all from targetEmail -> removes only targetEmail, leaves otherEmail untouched
    const delRes = (await mockInvoke("sweep_sender_execute", {
      accountId: "demo-1",
      messages: preview.messages,
      action: { kind: "delete" },
      keepLatest: false,
    })) as SweepResult;
    expect(delRes.affected).toBe(preview.totalCount);

    const afterTarget = (await mockInvoke("sweep_sender_preview", {
      accountId: "demo-1",
      senderEmail: targetEmail,
      folderPath: "INBOX",
    })) as SweepPreview;
    expect(afterTarget.totalCount).toBe(0);

    const afterOther = (await mockInvoke("sweep_sender_preview", {
      accountId: "demo-1",
      senderEmail: otherEmail!,
      folderPath: "INBOX",
    })) as SweepPreview;
    expect(afterOther.totalCount).toBeGreaterThanOrEqual(1);
  });
});

describe("subscriptionsUi unsubscribe security flows", () => {
  beforeEach(() => {
    subscriptionsUi.unsubscribePrompt = null;
    subscriptionsUi.sweepPrompt = null;
    vi.restoreAllMocks();
  });

  const sampleRef = { accountId: "demo-1", folder: "INBOX", uidValidity: 1, uid: 10 };

  it("opens confirmation with real host for verified one-click and never sends automatically", async () => {
    const spy = vi.spyOn(api, "unsubscribeOneClick").mockResolvedValue("unsub.example.com");

    subscriptionsUi.requestUnsubscribe(
      {
        httpsUrl: "https://unsub.example.com/optout",
        httpsHost: "unsub.example.com",
        oneClick: true,
        oneClickAllowed: true,
      },
      sampleRef,
      "Daily News",
      "news@example.com",
      false,
    );

    // Must never fire automatically before user confirmation
    expect(spy).not.toHaveBeenCalled();
    expect(subscriptionsUi.unsubscribePrompt).toEqual({
      mode: "oneClick",
      message: sampleRef,
      senderLabel: "Daily News",
      host: "unsub.example.com",
      busy: false,
    });

    await subscriptionsUi.confirmUnsubscribe();
    expect(spy).toHaveBeenCalledOnce();
    expect(spy).toHaveBeenCalledWith(sampleRef);
    expect(subscriptionsUi.unsubscribePrompt).toBeNull();
  });

  it("refuses one-click mode for unverified or Junk messages and falls back to guarded https confirmation", () => {
    const spy = vi.spyOn(api, "unsubscribeOneClick").mockResolvedValue("unsub.example.com");

    subscriptionsUi.requestUnsubscribe(
      {
        httpsUrl: "https://unsub.example.com/optout",
        httpsHost: "unsub.example.com",
        oneClick: true,
        oneClickAllowed: false,
      },
      sampleRef,
      "Sketchy List",
      "news@other.example",
      false,
    );

    expect(spy).not.toHaveBeenCalled();
    expect(subscriptionsUi.unsubscribePrompt?.mode).toBe("https");
    if (subscriptionsUi.unsubscribePrompt?.mode === "https") {
      expect(subscriptionsUi.unsubscribePrompt.note).toBe("unverified");
      expect(subscriptionsUi.unsubscribePrompt.host).toBe("unsub.example.com");
    }

    subscriptionsUi.requestUnsubscribe(
      {
        httpsUrl: "https://unsub.example.com/optout",
        httpsHost: "unsub.example.com",
        oneClick: true,
        oneClickAllowed: true,
      },
      sampleRef,
      "Junk List",
      "news@example.com",
      true,
    );

    expect(subscriptionsUi.unsubscribePrompt?.mode).toBe("https");
    if (subscriptionsUi.unsubscribePrompt?.mode === "https") {
      expect(subscriptionsUi.unsubscribePrompt.note).toBe("junk");
    }
  });

  it("prepares compose draft for mailto-only unsubscribe without auto-sending", () => {
    const composeSpy = vi.spyOn(mail, "composeMailto").mockImplementation(() => {});
    const mailto = {
      to: ["leave@lists.example.org"],
      cc: [],
      bcc: [],
      subject: "unsubscribe",
      body: "",
    };

    subscriptionsUi.requestUnsubscribe(
      {
        mailto,
        oneClick: false,
        oneClickAllowed: false,
      },
      sampleRef,
      "Lists",
      "list@lists.example.org",
      false,
    );

    expect(composeSpy).toHaveBeenCalledOnce();
    expect(composeSpy).toHaveBeenCalledWith(mailto);
    expect(subscriptionsUi.unsubscribePrompt).toBeNull();
  });
});
