import { describe, expect, it } from "vitest";
import { senderLabel } from "./format";

describe("senderLabel", () => {
  it("prefers the name, then the email", () => {
    expect(senderLabel([{ name: "Ana", email: "a@x.com" }, { name: null, email: "b@x.com" }])).toBe("Ana, b@x.com");
  });
  it("is empty when there is no sender or only blank entries", () => {
    expect(senderLabel([])).toBe("");
    expect(senderLabel([{ name: " ", email: "" }])).toBe("");
  });
});
