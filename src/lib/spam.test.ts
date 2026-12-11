import { describe, expect, it } from "vitest";
import { canOfferImages, spamActions, spamToastText } from "./spam";

describe("spam menu visibility", () => {
  it("Es spam outside Junk, No es spam only in Junk", () => {
    expect(spamActions(["inbox"])).toEqual({ spam: true, notSpam: false });
    expect(spamActions([null, "trash"])).toEqual({ spam: true, notSpam: false });
    expect(spamActions(["junk"])).toEqual({ spam: false, notSpam: true });
    expect(spamActions(["junk", "inbox"])).toEqual({ spam: true, notSpam: true });
    expect(spamActions([])).toEqual({ spam: false, notSpam: false });
  });

  it("never offers remote images in Junk", () => {
    expect(canOfferImages("junk")).toBe(false);
    expect(canOfferImages("inbox")).toBe(true);
    expect(canOfferImages(null)).toBe(true);
  });

  it("words the result", () => {
    expect(spamToastText(true, 1).en).toContain("spam");
    expect(spamToastText(false, 3).es).toContain("3 mensajes");
  });
});
