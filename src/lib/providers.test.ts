import { describe, expect, it } from "vitest";
import { accountColor, providerOf } from "./providers";

describe("providerOf", () => {
  it("recognizes Gmail hosts", () => {
    expect(providerOf("imap.gmail.com")).toBe("gmail");
    expect(providerOf("IMAP.GMAIL.COM")).toBe("gmail");
    expect(providerOf("imap.googlemail.com")).toBe("gmail");
  });
  it("recognizes Outlook hosts", () => {
    expect(providerOf("outlook.office365.com")).toBe("outlook");
    expect(providerOf("imap-mail.outlook.com")).toBe("outlook");
    expect(providerOf("imap.hotmail.com")).toBe("outlook");
  });
  it("falls back to generic, without matching look-alike domains", () => {
    expect(providerOf("imap.example.com")).toBe("generic");
    expect(providerOf("imap.notgmail.com")).toBe("generic");
    expect(providerOf("gmail.com.evil.test")).toBe("generic");
    expect(providerOf("")).toBe("generic");
    expect(providerOf(null)).toBe("generic");
  });
});

describe("accountColor", () => {
  it("is stable per id", () => {
    expect(accountColor("demo-1")).toBe(accountColor("demo-1"));
    expect(accountColor("demo-1")).toMatch(/^hsl\(/);
  });
});
