import { describe, expect, it } from "vitest";
import { displayAttachmentName } from "./attachment-risk";

describe("attachment display name", () => {
  it("drops bidi and control characters", () => {
    expect(displayAttachmentName("invoice\u202Efdp.exe")).toBe("invoicefdp.exe");
    expect(displayAttachmentName("a\u0000b.pdf")).toBe("ab.pdf");
  });
  it("drops other format characters", () => {
    expect(displayAttachmentName("a\u0890b\u{E0020}c.pdf")).toBe("abc.pdf");
  });
  it("leaves normal names alone", () => {
    expect(displayAttachmentName("factura enero.pdf")).toBe("factura enero.pdf");
  });
});
