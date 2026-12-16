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
    mail.list.unifiedFailures = [{ accountId: "a", kind: "host_paused", detail: "mail.example.com", error: "paused", retryAfter: 120 }];

    renderBar();
    const alert = screen.getByRole("alert");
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
});
