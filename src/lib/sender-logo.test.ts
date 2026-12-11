import { beforeEach, describe, expect, it, vi } from "vitest";

const getSenderLogo = vi.fn();
vi.mock("./api", () => ({ api: { getSenderLogo: (email: string) => getSenderLogo(email) } }));

import { MAX_REMEMBERED, logoState, resetSenderLogos, senderLogo } from "./sender-logo.svelte";

beforeEach(() => {
  getSenderLogo.mockReset();
  resetSenderLogos();
});

describe("senderLogo", () => {
  it("asks the backend once per domain (any address, any case) and remembers the answer", async () => {
    getSenderLogo.mockResolvedValue("data:image/png;base64,AAAA");
    const [a, b, c] = await Promise.all([senderLogo("a@x.example.com"), senderLogo("b@X.example.com"), senderLogo("c@other.org")]);
    expect(a).toBe("data:image/png;base64,AAAA");
    expect(b).toBe(a);
    expect(c).toBe(a);
    expect(getSenderLogo).toHaveBeenCalledTimes(2);
    await senderLogo("d@x.example.com");
    expect(getSenderLogo).toHaveBeenCalledTimes(2);
    // The backend gets the address and decides on the organisational domain itself: no message, no host rules here.
    expect(getSenderLogo).toHaveBeenNthCalledWith(1, "a@x.example.com");
  });
  it("treats a failure as no logo", async () => {
    getSenderLogo.mockRejectedValue(new Error("boom"));
    expect(await senderLogo("a@broken.example")).toBeNull();
  });
  it("asks again after a reset and signals it", async () => {
    getSenderLogo.mockResolvedValue(null);
    await senderLogo("a@x.example");
    const before = logoState.version;
    resetSenderLogos();
    expect(logoState.version).toBe(before + 1);
    await senderLogo("a@x.example");
    expect(getSenderLogo).toHaveBeenCalledTimes(2);
  });
  it("remembers a bounded number of domains, forgetting the least recently used", async () => {
    getSenderLogo.mockResolvedValue(null);
    await senderLogo("a@first.example");
    for (let i = 0; i < MAX_REMEMBERED - 1; i++) await senderLogo(`u@h${i}.example`);
    await senderLogo("a@first.example"); // still remembered, and now the most recent
    expect(getSenderLogo).toHaveBeenCalledTimes(MAX_REMEMBERED);
    await senderLogo("u@overflow.example"); // evicts h0, not first
    await senderLogo("a@first.example");
    expect(getSenderLogo).toHaveBeenCalledTimes(MAX_REMEMBERED + 1);
    await senderLogo("u@h0.example");
    expect(getSenderLogo).toHaveBeenCalledTimes(MAX_REMEMBERED + 2);
  });
});
