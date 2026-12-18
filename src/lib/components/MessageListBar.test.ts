// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { defaultOptions } from "#lib/search-all";
import { getLastCategory, setLastCategory } from "#lib/settings-nav";
import { mail } from "#lib/store.svelte";
import { raw, resetStore } from "#lib/test-support";
import type { Account } from "#lib/types";
import { ui } from "#lib/ui.svelte";
import MessageListBar from "./MessageListBar.svelte";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string, es: string) => (locale.value === "en" ? en : es), currentLocale: () => locale.value }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;

function renderBar() {
  return render(MessageListBar, {
    props: {
      query: mail.list.searchQuery,
      options: defaultOptions(),
      filtersOpen: false,
      onsearch: () => {},
      onreset: () => {},
      onscope: () => {},
      onclear: () => {},
    },
  });
}

beforeEach(() => {
  vi.restoreAllMocks();
  resetStore(mail);
  locale.value = "en";
  ui.settingsOpen = false;
  setLastCategory("general");
  mail.accounts.items = [account];
  mail.list.unified = false;
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.accounts.folders = { a: [{ path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true }] };
});
afterEach(cleanup);

describe("capped search notice", () => {
  it("renders only when complete === false, with the exact EN and ES wording", async () => {
    const messages = [raw(10), raw(9), raw(8)];
    vi.spyOn(api, "searchMessages")
      .mockResolvedValueOnce({ folder: "INBOX", total: 3, page: 0, pageSize: 100, uidValidity: 1, messages, matches: 42, complete: false })
      .mockResolvedValueOnce({ folder: "INBOX", total: 3, page: 0, pageSize: 100, uidValidity: 1, messages, matches: 3, complete: true });

    // Capped search (complete === false): EN notice shown.
    await mail.search("invoice");
    renderBar();
    expect(screen.getByText("Showing the newest 3 of at least 42 matches. Narrow the search to see older ones.")).toBeTruthy();

    // Exact ES wording.
    cleanup();
    locale.value = "es-419";
    renderBar();
    expect(screen.getByText("Se muestran los 3 más recientes de al menos 42 resultados. Acota la búsqueda para ver los anteriores.")).toBeTruthy();

    // Complete search (complete === true): notice must not appear.
    cleanup();
    locale.value = "en";
    await mail.search("invoice");
    renderBar();
    expect(screen.queryByText(/Narrow the search to see older ones/)).toBeNull();
  });
});

describe("unified failure banner", () => {
  it("shows password wording and Edit action (opening Settings → Accounts) with no countdown on auth failure", async () => {
    mail.list.unified = true;
    mail.list.unifiedFailures = [{ accountId: "a", kind: "auth", error: "bad password", retryAfter: 120 }];

    renderBar();
    const alert = screen.getByRole("alert");
    expect(alert.textContent).toContain("Check your password");
    expect(alert.textContent).not.toContain("Next attempt in");
    const editBtn = screen.getByRole("button", { name: "Edit" });
    await fireEvent.click(editBtn);
    expect(ui.settingsOpen).toBe(true);
    expect(getLastCategory()).toBe("accounts");

    cleanup();
    locale.value = "es-419";
    ui.settingsOpen = false;
    setLastCategory("general");
    renderBar();
    const esAlert = screen.getByRole("alert");
    expect(esAlert.textContent).toContain("Revisa la contraseña");
    expect(esAlert.textContent).not.toContain("Próximo intento en");
    const esEditBtn = screen.getByRole("button", { name: "Editar" });
    await fireEvent.click(esEditBtn);
    expect(ui.settingsOpen).toBe(true);
    expect(getLastCategory()).toBe("accounts");
  });

  it("shows retry timing in minutes alongside Retry on non-auth backoff failures and calls retryAccount before refresh", async () => {
    const order: string[] = [];
    const retryAccount = vi.spyOn(api, "retryAccount").mockImplementation(async () => {
      order.push("retryAccount");
      return null;
    });
    const refresh = vi.spyOn(mail, "refresh").mockImplementation(async () => {
      order.push("refresh");
    });
    mail.list.unified = true;
    mail.list.unifiedFailures = [{ accountId: "a", kind: "network", detail: "reset", error: "reset", retryAfter: 120 }];

    renderBar();
    const alert = screen.getByRole("alert");
    expect(alert.classList.contains("warn")).toBe(true);
    expect(alert.textContent).toContain("Next attempt in 2 min");
    const retryBtn = screen.getByRole("button", { name: "Retry" });
    await fireEvent.click(retryBtn);
    await vi.waitFor(() => expect(refresh).toHaveBeenCalledTimes(1));
    expect(retryAccount).toHaveBeenCalledWith("a");
    expect(order).toEqual(["retryAccount", "refresh"]);

    cleanup();
    locale.value = "es-419";
    renderBar();
    const esAlert = screen.getByRole("alert");
    expect(esAlert.textContent).toContain("Próximo intento en 2 min");
    expect(screen.getByRole("button", { name: "Reintentar" })).toBeTruthy();
  });

  it("renders host_paused-only unified failures calmly without .warn, does not spam retryAccount, and auto-retries after clamped retryAfter", async () => {
    vi.useFakeTimers();
    try {
      const retryAccount = vi.spyOn(api, "retryAccount").mockResolvedValue(null);
      const refresh = vi.spyOn(mail, "refresh").mockResolvedValue();
      mail.list.unified = true;
      mail.list.unifiedFailures = [{ accountId: "a", kind: "host_paused", detail: "mail.example.com", error: "paused", retryAfter: 120 }];

      renderBar();
      const banner = screen.getByRole("alert");
      expect(banner.classList.contains("warn")).toBe(false);
      expect(banner.classList.contains("calm")).toBe(true);
      expect(banner.textContent).toContain("Reconnecting to mail.example.com shortly.");
      expect(banner.textContent).toContain("Next attempt in 2 min");

      // Manual Retry in unified host_paused refreshes cleanly without hammering retryAccount.
      await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
      await vi.waitFor(() => expect(refresh).toHaveBeenCalledTimes(1));
      expect(retryAccount).not.toHaveBeenCalled();

      // Automatic quiet retry fires after retryAfter (120s).
      refresh.mockClear();
      await vi.advanceTimersByTimeAsync(119_000);
      expect(refresh).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(1_000);
      expect(refresh).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("cleans up the scheduled host_paused auto-retry on unmount", async () => {
    vi.useFakeTimers();
    try {
      const refresh = vi.spyOn(mail, "refresh").mockResolvedValue();
      mail.list.unified = true;
      mail.list.unifiedFailures = [{ accountId: "a", kind: "host_paused", detail: "mail.example.com", error: "paused", retryAfter: 10 }];

      const { unmount } = renderBar();
      unmount();
      await vi.advanceTimersByTimeAsync(15_000);
      expect(refresh).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("calls retryAccount before refresh when retrying syncError", async () => {
    const order: string[] = [];
    const retryAccount = vi.spyOn(api, "retryAccount").mockImplementation(async () => {
      order.push("retryAccount");
      return null;
    });
    const refresh = vi.spyOn(mail, "refresh").mockImplementation(async () => {
      order.push("refresh");
    });
    mail.list.unified = false;
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.syncError = "Connection failed";

    renderBar();
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await vi.waitFor(() => expect(refresh).toHaveBeenCalledTimes(1));
    expect(retryAccount).toHaveBeenCalledWith("a");
    expect(order).toEqual(["retryAccount", "refresh"]);
  });

  it("does not call retryAccount on single-folder host_paused Retry and cancels auto-retry on folder switch", async () => {
    vi.useFakeTimers();
    try {
      vi.spyOn(api, "cachedMessages").mockResolvedValue(null);
      vi.spyOn(api, "folderStatus").mockResolvedValue([]);
      vi.spyOn(api, "listMessages")
        .mockResolvedValueOnce({ folder: "INBOX", total: 1, page: 0, pageSize: 50, uidValidity: 1, messages: [raw(1)] })
        .mockRejectedValueOnce(Object.assign({ kind: "host_paused", detail: "mail.example.com", message: "paused", retryAfter: 90 }))
        .mockResolvedValue({ folder: "INBOX", total: 1, page: 0, pageSize: 50, uidValidity: 1, messages: [raw(1)] });
      const retryAccount = vi.spyOn(api, "retryAccount").mockResolvedValue(null);

      await mail.selectFolder("a", "INBOX");
      await mail.refresh();
      renderBar();

      await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
      expect(retryAccount).not.toHaveBeenCalled();

      vi.spyOn(api, "listMessages").mockRejectedValueOnce(
        Object.assign({ kind: "host_paused", detail: "mail.example.com", message: "paused", retryAfter: 1 }),
      );
      await mail.refresh();
      const refreshSpy = vi.spyOn(mail, "refresh").mockResolvedValue();
      await vi.advanceTimersByTimeAsync(2_000);
      expect(refreshSpy).not.toHaveBeenCalled();

      mail.resetList();
      await vi.advanceTimersByTimeAsync(10_000);
      expect(refreshSpy).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });
});
