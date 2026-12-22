import { describe, expect, it, vi } from "vitest";
import { printDocument, printMessage } from "./message-actions";
import type { MessageDetail } from "./types";

const target = { accountId: "account-b", folder: "Archive", uidValidity: 4, uid: 42 };
const detail: MessageDetail = {
  ...target, subject: "<hello>", from: [{ name: null, email: "a@example.test" }],
  to: [], cc: [], replyTo: [], date: null, messageId: null, references: [],
  html: "<p>safe message</p>", text: "", attachments: [], remoteImages: "blocked", trackersBlocked: 0, seen: true, flagged: false, senderState: { kind: "unknown" },
};

describe("print message", () => {
  it("fetches the exact ref and prints only the message in a network-blocked document", async () => {
    const fetch = vi.fn().mockResolvedValue(detail);
    const print = vi.fn();
    await printMessage(target, fetch, print);
    expect(fetch).toHaveBeenCalledWith(target);
    expect(print).toHaveBeenCalledOnce();
    const html = print.mock.calls[0][0] as string;
    expect(html).toContain("default-src 'none'");
    expect(html).toContain("&lt;hello&gt;");
    expect(html).toContain("<p>safe message</p>");
    expect(html).not.toContain("Message actions");
  });

  it("prints the isolated frame, never the application window", () => {
    const target = { print: vi.fn(), focus: vi.fn(), addEventListener: vi.fn() };
    const frame = { setAttribute: vi.fn(), style: { cssText: "" }, contentWindow: target, remove: vi.fn(), onload: () => {}, srcdoc: "" };
    const appPrint = vi.fn();
    vi.stubGlobal("window", { print: appPrint });
    vi.stubGlobal("document", { createElement: () => frame, body: { appendChild: vi.fn() } });
    try {
      printDocument("<p>message</p>");
      frame.onload();
      expect(target.print).toHaveBeenCalledOnce();
      expect(appPrint).not.toHaveBeenCalled();
      expect(frame.setAttribute).toHaveBeenCalledWith("sandbox", "allow-same-origin allow-modals");
    } finally { vi.unstubAllGlobals(); }
  });

  it("does not open print when the message fetch fails", async () => {
    const print = vi.fn();
    await expect(printMessage({ accountId: "a", folder: "INBOX", uidValidity: 1, uid: 1 }, vi.fn().mockRejectedValue(new Error("offline")), print)).rejects.toThrow("offline");
    expect(print).not.toHaveBeenCalled();
  });
});
