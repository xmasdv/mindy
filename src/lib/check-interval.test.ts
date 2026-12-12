import { describe, expect, it } from "vitest";
import { mockInvoke } from "./mock";
import { CHECK_OPTIONS, checkValue, parseCheckValue } from "./check-interval";
import { mail } from "./store.svelte";
import type { Account } from "./types";

describe("check interval setting", () => {
  it("offers automatic, 1, 3, 5 and 10 minutes", () => {
    expect(CHECK_OPTIONS.map((o) => o.minutes)).toEqual([null, 1, 3, 5, 10]);
  });

  it("maps saved settings to select values and back", () => {
    expect(checkValue(undefined)).toBe("auto");
    expect(checkValue(null)).toBe("auto");
    expect(checkValue(7)).toBe("auto");
    expect(checkValue(3)).toBe("3");
    expect(parseCheckValue("auto")).toBeNull();
    expect(parseCheckValue("10")).toBe(10);
    expect(parseCheckValue("nonsense")).toBeNull();
  });

  it("is saved per account by the browser preview and rejects other values", async () => {
    await mockInvoke("set_check_interval", { accountId: "demo-1", minutes: 5 });
    const list = (await mockInvoke("list_accounts", {})) as Account[];
    expect(list.find((a) => a.id === "demo-1")?.checkMinutes).toBe(5);
    expect(list.find((a) => a.id === "demo-2")?.checkMinutes ?? null).toBeNull();
    await expect(mockInvoke("set_check_interval", { accountId: "demo-1", minutes: 2 })).rejects.toMatchObject({ kind: "invalid", detail: "check_minutes" });
    await expect(mockInvoke("set_check_interval", { accountId: "nope", minutes: 1 })).rejects.toMatchObject({ kind: "not_found" });
    await mockInvoke("set_check_interval", { accountId: "demo-1", minutes: null });
  });

  it("the store updates the account and keeps the previous value when saving fails", async () => {
    mail.accounts.items = [{ id: "demo-1", displayName: "A", email: "a@x.test", username: "a", imap: { host: "h", port: 1, security: "tls" }, smtp: { host: "h", port: 1, security: "tls" }, auth: "password" }];
    await mail.setCheckInterval("demo-1", 3);
    expect(mail.accounts.items[0].checkMinutes).toBe(3);
    await mail.setCheckInterval("demo-1", 4); // the preview rejects it
    expect(mail.accounts.items[0].checkMinutes).toBe(3);
    await mail.setCheckInterval("demo-1", null);
    expect(mail.accounts.items[0].checkMinutes).toBeNull();
  });
});
