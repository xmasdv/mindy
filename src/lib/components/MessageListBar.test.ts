// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { defaultOptions } from "#lib/search-all";
import { mail } from "#lib/store.svelte";
import { raw, resetStore } from "#lib/test-support";
import type { Account } from "#lib/types";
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
