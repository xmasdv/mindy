import { describe, expect, it } from "vitest";
import config from "../../src-tauri/tauri.conf.json";

describe("main window drag configuration", () => {
  it("keeps native OS file drops enabled", () => {
    expect(config.app.windows[0].dragDropEnabled).toBe(true);
  });
});
