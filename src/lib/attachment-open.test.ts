import { describe, expect, it } from "vitest";
import { chipKeyOpens } from "./attachment-open";

describe("attachment chip routing", () => {
  const chip = {};
  it("Enter on the focused chip opens it", () => {
    expect(chipKeyOpens({ key: "Enter", target: chip, currentTarget: chip })).toBe(true);
  });
  it("Enter on the Save button inside does not", () => {
    expect(chipKeyOpens({ key: "Enter", target: {}, currentTarget: chip })).toBe(false);
  });
  it("other keys do not open", () => {
    expect(chipKeyOpens({ key: " ", target: chip, currentTarget: chip })).toBe(false);
  });
});
