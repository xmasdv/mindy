// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mail } from "#lib/store.svelte";
import { resetStore } from "#lib/test-support";
import type { Account } from "#lib/types";
import Sidebar from "./Sidebar.svelte";

const locale = vi.hoisted(() => ({ value: "en" as "en" | "es-419" }));
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string, es: string) => (locale.value === "en" ? en : es), currentLocale: () => locale.value }));

const account = {
  id: "a",
  email: "ada@example.com",
  username: "ada@example.com",
  displayName: "Ada",
  imap: { host: "imap.example.com", port: 993, security: "tls" },
  smtp: { host: "smtp.example.com", port: 465, security: "tls" },
  auth: "password",
} as Account;

beforeEach(() => {
  vi.restoreAllMocks();
  locale.value = "en";
  resetStore(mail);
  mail.accounts.items = [account];
  mail.accounts.expanded = { a: true };
  mail.accounts.foldersLoading = {};
  mail.accounts.foldersError = {};
});
afterEach(cleanup);

describe("S4 sidebar folder tree resilience", () => {
  it("keeps rendering already-loaded folder trees when foldersError occurs on refresh", () => {
    mail.accounts.folders = {
      a: [
        { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
        { path: "Sent", name: "Sent", delimiter: "/", role: "sent", selectable: true },
      ],
    };
    mail.accounts.foldersError = { a: "Reconnecting to imap.example.com shortly." };

    render(Sidebar);

    expect(screen.getByText("Inbox")).toBeTruthy();
    expect(screen.getByText("Sent")).toBeTruthy();
    expect(screen.queryByText("Reconnecting to imap.example.com shortly.")).toBeNull();
  });

  it("shows the inline folder error when no folders are loaded yet", () => {
    mail.accounts.folders = {};
    mail.accounts.foldersError = { a: "Could not load folders." };

    render(Sidebar);

    expect(screen.getByText("Could not load folders.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy();
  });
});
