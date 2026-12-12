import { describe, expect, it } from "vitest";
import { applyWatcherStatus } from "./types";
import { mail } from "./store.svelte";

describe("watcher status", () => {
  it("records an error and clears it when the watcher recovers", () => {
    const failed = applyWatcherStatus({}, { accountId: "a", state: "error", error: "timed out" });
    expect(failed).toEqual({ a: "timed out" });
    expect(applyWatcherStatus(failed, { accountId: "b", state: "idle" })).toEqual({ a: "timed out" });
    expect(applyWatcherStatus(failed, { accountId: "a", state: "connected" })).toEqual({});
    expect(failed).toEqual({ a: "timed out" });
  });

  it("is exposed by the store for the sidebar badge", () => {
    mail.watcherStatus({ accountId: "x", state: "error", error: "boom" });
    expect(mail.accounts.watcherErrors.x).toBe("boom");
    mail.watcherStatus({ accountId: "x", state: "idle" });
    expect(mail.accounts.watcherErrors.x).toBeUndefined();
  });
});
