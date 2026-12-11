import { beforeEach, describe, expect, it, vi } from "vitest";

const getSenderLogo = vi.fn();
vi.mock("./api", () => ({ api: { getSenderLogo: (message: unknown) => getSenderLogo(message) } }));

import type { MessageRef } from "./types";
import { MAX_REMEMBERED, logoDomain, logoState, resetSenderLogos, senderLogo } from "./sender-logo.svelte";

/** The ref of message `uid` of a folder: a different message is a different question. */
const msg = (uid: number | string): MessageRef => ({ accountId: "a", folder: "INBOX", uidValidity: 1, uid: Number(String(uid).replace(/\D/g, "")) || 0 });

beforeEach(() => {
  getSenderLogo.mockReset();
  resetSenderLogos();
});

describe("logoDomain", () => {
  it("normalizes the host of an address without reducing it", () => {
    expect(logoDomain("noreply@Mail.GitHub.com")).toBe("mail.github.com");
    expect(logoDomain("<a@news.bbc.co.uk>")).toBe("news.bbc.co.uk");
    expect(logoDomain("x@tenant.github.io")).toBe("tenant.github.io");
    expect(logoDomain("x@example.org.")).toBe("example.org");
  });
  it("rejects what is not a public host name", () => {
    for (const bad of ["", "nobody", "me@localhost", "me@192.168.0.1", "me@exa mple.com", "me@bücher.de", "me@a..com"]) {
      expect(logoDomain(bad), bad).toBeNull();
    }
  });
});

describe("senderLogo", () => {
  it("asks the backend once per host and message and remembers the answer", async () => {
    getSenderLogo.mockResolvedValue("data:image/png;base64,AAAA");
    const [a, b, c] = await Promise.all([senderLogo("a@x.example.com", msg(1)), senderLogo("b@X.example.com", msg(1)), senderLogo("c@other.org", msg(1))]);
    expect(a).toBe("data:image/png;base64,AAAA");
    expect(b).toBe(a);
    expect(c).toBe(a);
    expect(getSenderLogo).toHaveBeenCalledTimes(2);
    await senderLogo("d@x.example.com", msg(1));
    expect(getSenderLogo).toHaveBeenCalledTimes(2);
  });
  it("never reuses one message's answer for another message of the same domain", async () => {
    getSenderLogo.mockResolvedValueOnce("data:image/png;base64,AAAA").mockResolvedValueOnce(null);
    expect(await senderLogo("a@bank.example", msg(2))).toBe("data:image/png;base64,AAAA");
    expect(await senderLogo("a@bank.example", msg(3))).toBeNull();
    expect(getSenderLogo).toHaveBeenCalledTimes(2);
    // The backend gets the message itself (it reads the headers), never just the address.
    expect(getSenderLogo).toHaveBeenNthCalledWith(1, msg(2));
    expect(getSenderLogo).toHaveBeenNthCalledWith(2, msg(3));
  });
  it("never asks for unusable addresses and treats failures as no logo", async () => {
    expect(await senderLogo("nobody", msg(9))).toBeNull();
    expect(getSenderLogo).not.toHaveBeenCalled();
    getSenderLogo.mockRejectedValue(new Error("boom"));
    expect(await senderLogo("a@broken.example", msg(9))).toBeNull();
  });
  it("asks again after a reset and signals it", async () => {
    getSenderLogo.mockResolvedValue(null);
    await senderLogo("a@x.example", msg(9));
    const before = logoState.version;
    resetSenderLogos();
    expect(logoState.version).toBe(before + 1);
    await senderLogo("a@x.example", msg(9));
    expect(getSenderLogo).toHaveBeenCalledTimes(2);
  });
  it("remembers a bounded number of hosts, forgetting the least recently used", async () => {
    getSenderLogo.mockResolvedValue(null);
    await senderLogo("a@first.example", msg(9));
    for (let i = 0; i < MAX_REMEMBERED - 1; i++) await senderLogo(`u@h${i}.example`, msg(9));
    await senderLogo("a@first.example", msg(9)); // still remembered, and now the most recent
    expect(getSenderLogo).toHaveBeenCalledTimes(MAX_REMEMBERED);
    await senderLogo("u@overflow.example", msg(9)); // evicts h0, not first
    await senderLogo("a@first.example", msg(9));
    expect(getSenderLogo).toHaveBeenCalledTimes(MAX_REMEMBERED + 1);
    await senderLogo("u@h0.example", msg(9));
    expect(getSenderLogo).toHaveBeenCalledTimes(MAX_REMEMBERED + 2);
  });
});
