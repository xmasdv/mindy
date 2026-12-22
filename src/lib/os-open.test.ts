import { describe, expect, it, vi } from "vitest";
import { connectOsOpen, handleOsOpenEvent, mailtoDraft, plainTextToHtml } from "./os-open";
import type { MailtoDraft, OsOpenEvent } from "./types";

describe("mailto draft conversion", () => {
  it("escapes plain-text body lines into safe HTML paragraphs", () => {
    expect(plainTextToHtml("")).toBe("");
    expect(plainTextToHtml("Hello <script>alert(1)</script> & team\n\nThanks")).toBe(
      "<p>Hello &lt;script&gt;alert(1)&lt;/script&gt; &amp; team</p><p></p><p>Thanks</p>",
    );
  });

  it("maps parsed mailto fields into a new ComposeDraft without auto-sending", () => {
    const mailto: MailtoDraft = {
      to: ["ana@example.com", "bob@example.com"],
      cc: ["carol@example.com"],
      bcc: ["hidden@example.com"],
      subject: "Quarterly review",
      body: "Hi team,\nSee notes.",
    };
    const draft = mailtoDraft("acc-1", mailto);
    expect(draft).toEqual({
      mode: "new",
      accountId: "acc-1",
      to: "ana@example.com, bob@example.com",
      cc: "carol@example.com",
      bcc: "hidden@example.com",
      subject: "Quarterly review",
      quote: "",
      inReplyTo: null,
      references: [],
      forward: null,
      initialBody: "Hi team,\nSee notes.",
    });
  });
});

describe("OS open event routing", () => {
  it("waits for accounts before opening a mailto compose draft", async () => {
    const order: string[] = [];
    const ensureAccounts = vi.fn(async () => {
      order.push("accounts");
    });
    const composeMailto = vi.fn((draft: MailtoDraft) => {
      order.push(`compose:${draft.to.join(",")}:${draft.subject}`);
    });
    const openLocalEml = vi.fn(async () => "message-1");

    const event: OsOpenEvent = {
      kind: "mailto",
      to: ["ana@example.com"],
      cc: ["cc@example.com"],
      bcc: [],
      subject: "Hello",
      body: "Body text",
    };

    await handleOsOpenEvent(event, { ensureAccounts, composeMailto, openLocalEml });
    expect(order).toEqual(["accounts", "compose:ana@example.com:Hello"]);
    expect(openLocalEml).not.toHaveBeenCalled();
  });

  it("opens a local .eml reader window immediately without requiring accounts", async () => {
    const ensureAccounts = vi.fn(async () => {});
    const composeMailto = vi.fn();
    const openLocalEml = vi.fn(async () => "message-2");

    await handleOsOpenEvent(
      { kind: "eml", localId: "550e8400-e29b-41d4-a716-446655440000", fileName: "memo.eml" },
      { ensureAccounts, composeMailto, openLocalEml },
    );
    expect(ensureAccounts).not.toHaveBeenCalled();
    expect(composeMailto).not.toHaveBeenCalled();
    expect(openLocalEml).toHaveBeenCalledWith("550e8400-e29b-41d4-a716-446655440000");
  });

  it("reports errors calmly instead of throwing when opening a local .eml fails", async () => {
    const onError = vi.fn();
    await handleOsOpenEvent(
      { kind: "eml", localId: "missing", fileName: "bad.eml" },
      {
        ensureAccounts: vi.fn(async () => {}),
        composeMailto: vi.fn(),
        openLocalEml: vi.fn(async () => {
          throw new Error("not found");
        }),
        onError,
      },
    );
    expect(onError).toHaveBeenCalledTimes(1);
  });

  it("drains cold-start opens after subscribing to live shell:os-open events", async () => {
    const seen: OsOpenEvent[] = [];
    let emitLive: ((e: OsOpenEvent) => void) | undefined;
    const unlisten = vi.fn();

    const cold: OsOpenEvent = {
      kind: "eml",
      localId: "cold-id",
      fileName: "cold.eml",
    };
    const live: OsOpenEvent = {
      kind: "mailto",
      to: ["live@example.com"],
      cc: [],
      bcc: [],
      subject: "Live",
      body: "",
    };

    const stop = await connectOsOpen(
      {
        ensureAccounts: async () => {},
        composeMailto: (d) => seen.push({ kind: "mailto", ...d }),
        openLocalEml: async (localId) => {
          seen.push({ kind: "eml", localId, fileName: "cold.eml" });
          return "message-1";
        },
      },
      {
        takePending: async () => [cold],
        subscribe: async (handler) => {
          emitLive = handler;
          return unlisten;
        },
      },
    );

    expect(seen).toEqual([cold]);
    emitLive!(live);
    await vi.waitFor(() => expect(seen).toEqual([cold, live]));
    stop();
    expect(unlisten).toHaveBeenCalledOnce();
  });
});
