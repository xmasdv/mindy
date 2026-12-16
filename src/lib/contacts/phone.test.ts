import { describe, expect, it } from "vitest";
import { normalizePhone, telUrl, whatsappUrl } from "./phone";

describe("normalizePhone (default country Argentina)", () => {
  it("writes a local mobile with the 15 as +54 9 and the area code", () => {
    expect(normalizePhone("011 15 4555-0101")).toBe("+5491145550101");
    expect(normalizePhone("0351 15-555-0144")).toBe("+5493515550144");
  });

  it("keeps an international mobile that already has the 9", () => {
    expect(normalizePhone("+54 9 351 555-0144")).toBe("+5493515550144");
    expect(normalizePhone("0054 9 11 4555 0101")).toBe("+5491145550101");
  });

  it("adds the 9 to an international mobile written with the 15", () => {
    expect(normalizePhone("+54 11 15 4555 0101")).toBe("+5491145550101");
  });

  it("writes a national landline with +54 and no 9", () => {
    expect(normalizePhone("11 4555-0101")).toBe("+541145550101");
    expect(normalizePhone("+54 11 4555-0101")).toBe("+541145550101");
  });

  it("refuses text that is not a number", () => {
    expect(normalizePhone("")).toBeNull();
    expect(normalizePhone("call me")).toBeNull();
    expect(normalizePhone("123")).toBeNull();
  });
});

describe("normalizePhone (other countries)", () => {
  it("keeps an already international number as it is", () => {
    expect(normalizePhone("+1 (415) 555-2671")).toBe("+14155552671");
    expect(normalizePhone("+34 612 345 678")).toBe("+34612345678");
    expect(normalizePhone("+1 (415) 555-2671", "AR")).toBe("+14155552671");
  });

  it("adds the default country code to a national number, dropping the trunk 0", () => {
    expect(normalizePhone("(415) 555-2671", "US")).toBe("+14155552671");
    expect(normalizePhone("0612 345 678", "ES")).toBe("+34612345678");
    expect(normalizePhone("0 11 99123 4567", "BR")).toBe("+5511991234567");
  });

  it("refuses an unknown country", () => {
    expect(normalizePhone("0612345678", "ZZ")).toBeNull();
  });

  it("refuses a number too long for E.164", () => {
    expect(normalizePhone("+1234567890123456")).toBeNull();
  });
});

describe("tel and WhatsApp links", () => {
  it("builds tel: with the + and digits, and wa.me with digits only", () => {
    expect(telUrl("+5491145550101")).toBe("tel:+5491145550101");
    expect(whatsappUrl("+5491145550101")).toBe("https://wa.me/5491145550101");
  });
});
