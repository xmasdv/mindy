// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/svelte";
import { flushSync } from "svelte";
import { mail } from "#lib/store.svelte";
import { defaultOptions } from "#lib/search-all";
import RateLimitBanner from "./RateLimitBanner.svelte";
import MessageListBar from "./MessageListBar.svelte";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({
  tr: (en: string, es: string) => (locale.value === "en" ? en : es),
  currentLocale: () => locale.value,
}));

const ACCOUNT = {
  id: "a",
  displayName: "Ana",
  email: "ana@gmail.com",
  username: "ana@gmail.com",
  imap: { host: "imap.gmail.com", port: 993, security: "tls" as const },
  smtp: { host: "smtp.gmail.com", port: 465, security: "tls" as const },
  auth: "google-oauth" as const,
  specialFolders: {},
};

beforeEach(() => {
  locale.value = "en";
  mail.accounts.items = [ACCOUNT];
  mail.accounts.rateLimited = {};
  mail.list.unified = false;
  mail.list.unifiedFailures = [];
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.list.syncError = null;
  mail.list.listError = null;
  mail.list.messages = [];
  mail.list.searchActive = false;
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  locale.value = "en";
  mail.accounts.rateLimited = {};
});

describe("RateLimitBanner", () => {
  it("renders a calm banner with the real retry countdown and updates live", async () => {
    vi.useFakeTimers();
    const base = new Date("2026-12-28T10:00:00Z").getTime();
    vi.setSystemTime(base);

    const { unmount } = render(RateLimitBanner, {
      props: { retryAtMs: base + 30_000 },
    });

    const banner = screen.getByRole("status");
    expect(banner.classList.contains("calm")).toBe(true);
    expect(banner.classList.contains("warn")).toBe(false);
    expect(banner.textContent).toContain("Your mail provider is temporarily limiting connections.");
    expect(banner.textContent).toContain("Retrying in 30 s.");

    await vi.advanceTimersByTimeAsync(10_000);
    expect(banner.textContent).toContain("Retrying in 20 s.");

    await vi.advanceTimersByTimeAsync(20_000);
    expect(banner.textContent).toContain("Retrying shortly.");

    unmount();
  });

  it("renders the account label and Spanish neutral 'tú' copy when localized", () => {
    vi.useFakeTimers();
    const base = new Date("2026-12-28T10:00:00Z").getTime();
    vi.setSystemTime(base);
    locale.value = "es-419";

    render(RateLimitBanner, {
      props: { retryAtMs: base + 120_000, account: "ana@gmail.com" },
    });

    const banner = screen.getByRole("status");
    expect(banner.textContent).toContain(
      "ana@gmail.com: Tu proveedor de correo está limitando las conexiones temporalmente. Reintentando en 2 min.",
    );
  });

  it("shows on MessageListBar when an account is rate-limited and clears automatically when state clears", () => {
    vi.useFakeTimers();
    const base = new Date("2026-12-28T10:00:00Z").getTime();
    vi.setSystemTime(base);

    render(MessageListBar, {
      props: {
        query: "",
        options: defaultOptions(),
        filtersOpen: false,
        onsearch: vi.fn(),
        onreset: vi.fn(),
        onscope: vi.fn(),
        onclear: vi.fn(),
      },
    });

    expect(screen.queryByRole("status")).toBeNull();

    flushSync(() => {
      mail.rateLimitChanged({ accountId: "a", retryAtMs: base + 60_000 });
    });

    const banner = screen.getByRole("status");
    expect(banner.classList.contains("calm")).toBe(true);
    expect(banner.textContent).toContain("Your mail provider is temporarily limiting connections.");
    expect(banner.textContent).toContain("Retrying in 1 min.");

    // Clearing after a successful IMAP command removes the banner cleanly.
    flushSync(() => {
      mail.rateLimitChanged({ accountId: "a" });
    });
    expect(screen.queryByRole("status")).toBeNull();
  });
});
