import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { applyRateLimitEvent, formatRetryIn } from "./rate-limit";
import { mail } from "./store.svelte";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string, es: string) => (locale.value === "en" ? en : es),
  currentLocale: () => locale.value,
}));

beforeEach(() => {
  locale.value = "en";
});

afterEach(() => {
  locale.value = "en";
  mail.accounts.rateLimited = {};
});

describe("applyRateLimitEvent", () => {
  it("sets, updates, and clears per-account retry timestamps without affecting other accounts", () => {
    const first = applyRateLimitEvent({}, { accountId: "a", retryAtMs: 1_700_000_030_000 });
    expect(first).toEqual({ a: 1_700_000_030_000 });

    const both = applyRateLimitEvent(first, { accountId: "b", retryAtMs: 1_700_000_060_000 });
    expect(both).toEqual({ a: 1_700_000_030_000, b: 1_700_000_060_000 });

    // Backoff advances for account a.
    const updated = applyRateLimitEvent(both, { accountId: "a", retryAtMs: 1_700_000_120_000 });
    expect(updated).toEqual({ a: 1_700_000_120_000, b: 1_700_000_060_000 });

    // Clearing event (retryAtMs omitted) removes only account a.
    const cleared = applyRateLimitEvent(updated, { accountId: "a" });
    expect(cleared).toEqual({ b: 1_700_000_060_000 });
  });
});

describe("formatRetryIn", () => {
  it("formats remaining seconds, minutes, and imminent retries in English and Spanish", () => {
    const now = 1_700_000_000_000;
    expect(formatRetryIn(now + 30_000, now)).toBe("Retrying in 30 s");
    expect(formatRetryIn(now + 120_000, now)).toBe("Retrying in 2 min");
    expect(formatRetryIn(now, now)).toBe("Retrying shortly");
    expect(formatRetryIn(now - 5_000, now)).toBe("Retrying shortly");

    locale.value = "es-419";
    expect(formatRetryIn(now + 30_000, now)).toBe("Reintentando en 30 s");
    expect(formatRetryIn(now + 120_000, now)).toBe("Reintentando en 2 min");
    expect(formatRetryIn(now, now)).toBe("Reintentando en breve");
  });
});

describe("mail.rateLimitChanged", () => {
  it("records and clears rate-limit state on the store", () => {
    mail.rateLimitChanged({ accountId: "acc-1", retryAtMs: 1_700_000_090_000 });
    expect(mail.accounts.rateLimited["acc-1"]).toBe(1_700_000_090_000);

    mail.rateLimitChanged({ accountId: "acc-1" });
    expect(mail.accounts.rateLimited["acc-1"]).toBeUndefined();
  });
});
