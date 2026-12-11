import { describe, expect, it } from "vitest";
import { accountChipLabel } from "./account-chip";

const acc = (id: string, displayName: string, email: string) => ({ id, displayName, email });

describe("accountChipLabel", () => {
  it("uses a short unique display name", () => {
    const a = acc("1", "Trabajo", "ana@corp.com");
    expect(accountChipLabel(a, [a, acc("2", "Casa", "ana@gmail.com")])).toBe("Trabajo");
  });
  it("falls back to the local part when the name is empty", () => {
    const a = acc("1", " ", "ana@corp.com");
    expect(accountChipLabel(a, [a, acc("2", "Casa", "luis@gmail.com")])).toBe("ana");
  });
  it("falls back when the name is too long", () => {
    const a = acc("1", "Una cuenta con nombre larguísimo", "ana@corp.com");
    expect(accountChipLabel(a, [a])).toBe("ana");
  });
  it("two accounts with the same display name fall back to email parts", () => {
    const a = acc("1", "Chris", "chris@gmail.com");
    const b = acc("2", "chris", "work@gmail.com");
    expect(accountChipLabel(a, [a, b])).toBe("chris");
    expect(accountChipLabel(b, [a, b])).toBe("work");
  });
  it("same name and local part: uses the domain", () => {
    const a = acc("1", "Chris", "chris@gmail.com");
    const b = acc("2", "Chris", "chris@outlook.com");
    expect(accountChipLabel(a, [a, b])).toBe("gmail.com");
    expect(accountChipLabel(b, [a, b])).toBe("outlook.com");
  });
  it("same everything but id: full email", () => {
    const a = acc("1", "", "chris@gmail.com");
    const b = acc("2", "", "chris@gmail.com");
    expect(accountChipLabel(a, [a, b])).toBe("chris@gmail.com");
  });
});
