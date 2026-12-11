import { beforeEach, describe, expect, it } from "vitest";
import { DEFAULT_CATEGORY, SETTINGS_CATEGORIES, getLastCategory, isSettingsCategory, moveCategory, setLastCategory } from "./settings-nav";

describe("settings navigation", () => {
  beforeEach(() => setLastCategory(DEFAULT_CATEGORY));

  it("starts on General", () => {
    expect(getLastCategory()).toBe("general");
  });

  it("remembers the selected category", () => {
    setLastCategory("privacy");
    expect(getLastCategory()).toBe("privacy");
  });

  it("opens a specific category programmatically and ignores unknown ones", () => {
    expect(setLastCategory("notifications")).toBe("notifications");
    expect(setLastCategory("nope")).toBe("notifications");
    expect(isSettingsCategory("nope")).toBe(false);
    expect(isSettingsCategory("updates")).toBe(true);
  });

  it("moves with arrow keys, wrapping at the ends", () => {
    expect(moveCategory("general", "ArrowDown")).toBe("appearance");
    expect(moveCategory("general", "ArrowUp")).toBe("about");
    expect(moveCategory("about", "ArrowDown")).toBe("general");
    expect(moveCategory("reading", "Home")).toBe("general");
    expect(moveCategory("reading", "End")).toBe("about");
    expect(moveCategory("reading", "Enter")).toBeNull();
    expect(SETTINGS_CATEGORIES).toHaveLength(9);
    expect(isSettingsCategory("about")).toBe(true);
  });
});
