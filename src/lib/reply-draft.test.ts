import { describe, expect, it } from "vitest";
import { forwardDraft, replyDraft } from "./format";
import type { Account, MessageDetail } from "./types";

const account = { id: "a", email: "ada@example.com", username: "ada@example.com" } as Account;
const message = {
  from: [{ name: "Alan Turing", email: "alan@example.org" }],
  replyTo: [],
  to: [{ name: "Ada", email: "ada@example.com" }, { name: "Grace", email: "grace@example.org" }],
  cc: [{ name: "Charles", email: "charles@example.org" }, { name: "Ada", email: "ADA@example.com" }],
  subject: "Planning",
  html: "<p>Hi</p>",
  date: null,
  messageId: "<m1@example.org>",
  references: [],
  attachments: [],
} as unknown as MessageDetail;

describe("reply and forward drafts", () => {
  it("reply addresses only the sender", () => {
    const d = replyDraft(account, message, false);
    expect(d.to).toContain("alan@example.org");
    expect(d.to).not.toContain("grace@example.org");
    expect(d.cc).toBe("");
    expect(d.subject).toBe("Re: Planning");
    expect(d.inReplyTo).toBe("<m1@example.org>");
  });

  it("reply all keeps other recipients and drops your own address", () => {
    const d = replyDraft(account, message, true);
    expect(d.to).toContain("alan@example.org");
    expect(d.to).toContain("grace@example.org");
    expect(d.cc).toContain("charles@example.org");
    expect(`${d.to} ${d.cc}`.toLowerCase()).not.toContain("ada@example.com");
  });

  it("forward starts without recipients and prefixes the subject", () => {
    const d = forwardDraft(account, message);
    expect(d.to).toBe("");
    expect(d.subject).toMatch(/^Fwd: Planning$/);
  });
});
