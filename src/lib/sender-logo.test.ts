import { beforeEach, describe, expect, it, vi } from "vitest";

const getSenderLogo = vi.fn();
vi.mock("./api", () => ({ api: { getSenderLogo: (email: string) => getSenderLogo(email) } }));

import { logoDomain, logoState, resetSenderLogos, senderLogo } from "./sender-logo.svelte";

beforeEach(() => {
  getSenderLogo.mockReset();
  resetSenderLogos();
});

describe("logoDomain", () => {
  it("reduces hosts to the registrable domain", () => {
    expect(logoDomain("noreply@mail.github.com")).toBe("github.com");
    expect(logoDomain("<a@news.bbc.co.uk>")).toBe("bbc.co.uk");
    expect(logoDomain("x@bancos.galicia.com.ar")).toBe("galicia.com.ar");
    expect(logoDomain("x@example.org.")).toBe("example.org");
  });
  it("rejects what is not a public host name", () => {
    for (const bad of ["", "nobody", "me@localhost", "me@192.168.0.1", "me@exa mple.com", "me@bücher.de", "me@a..com"]) {
      expect(logoDomain(bad), bad).toBeNull();
    }
  });
});

describe("senderLogo", () => {
  it("asks the backend once per domain and remembers the answer", async () => {
    getSenderLogo.mockResolvedValue("data:image/png;base64,AAAA");
    const [a, b, c] = await Promise.all([senderLogo("a@x.example.com"), senderLogo("b@y.example.com"), senderLogo("c@other.org")]);
    expect(a).toBe("data:image/png;base64,AAAA");
    expect(b).toBe(a);
    expect(c).toBe(a);
    expect(getSenderLogo).toHaveBeenCalledTimes(2);
    await senderLogo("d@example.com");
    expect(getSenderLogo).toHaveBeenCalledTimes(2);
  });
  it("never asks for unusable addresses and treats failures as no logo", async () => {
    expect(await senderLogo("nobody")).toBeNull();
    expect(getSenderLogo).not.toHaveBeenCalled();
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
});
