import { describe, expect, it } from "vitest";
import { classifyForMock, displayAttachmentName, riskWarning } from "./attachment-risk";

describe("attachment risk warning", () => {
  it("safe files need no warning", () => {
    expect(riskWarning({ kind: "safe" })).toBeNull();
  });
  it("double extensions name both extensions", () => {
    const w = riskWarning({ kind: "doubleExtension", shown: "pdf", real: "exe" })!;
    expect(w.title.es).toBe("Este archivo puede ser peligroso");
    expect(w.message.es).toContain("Parece un .pdf pero en realidad es un .exe");
    expect(w.confirm.es).toBe("Guardar igual");
  });
  it("dangerous files name the real extension", () => {
    const w = riskWarning({ kind: "dangerous", ext: "scr" })!;
    expect(w.message.es).toContain(".scr");
    expect(w.message.en).toContain(".scr");
  });
  it("display name drops bidi and control characters", () => {
    expect(displayAttachmentName("invoice\u202Efdp.exe")).toBe("invoicefdp.exe");
    expect(displayAttachmentName("a\u0000b.pdf")).toBe("ab.pdf");
  });
  it("mock classification mirrors the backend rules", () => {
    expect(classifyForMock("a.pdf")).toEqual({ kind: "safe" });
    expect(classifyForMock("a.exe")).toEqual({ kind: "dangerous", ext: "exe" });
    expect(classifyForMock("a.pdf.exe")).toEqual({ kind: "doubleExtension", shown: "pdf", real: "exe" });
  });
});
