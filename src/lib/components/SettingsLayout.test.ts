// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mail } from "#lib/store.svelte";
import { resetStore } from "#lib/test-support";
import type { Account } from "#lib/types";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en", setLocale: () => {} }));

const { default: AccountsSettings } = await import("./AccountsSettings.svelte");
const { default: GeneralSettings } = await import("./GeneralSettings.svelte");
const { default: SignaturesSettings } = await import("./SignaturesSettings.svelte");
const { default: PrivacySettings } = await import("./PrivacySettings.svelte");

beforeEach(() => {
  resetStore(mail);
  mail.accounts.items = [{ id: "a", email: "ada@example.com", displayName: "Ada", imap: { host: "imap.example.com", port: 993, security: "tls" }, smtp: { host: "smtp.example.com", port: 465, security: "tls" } }] as unknown as Account[];
});
afterEach(cleanup);

/** The section heading named `name`, which must be the one shared heading of Settings. */
const section = (name: string) => {
  const heading = screen.getByRole("heading", { level: 4, name });
  expect(heading.classList.contains("section-title"), `${name} uses the shared section heading`).toBe(true);
  return heading;
};

describe("Settings sections share one heading", () => {
  it("except Accounts, whose only section would repeat the page name; its action stays", () => {
    render(AccountsSettings);
    expect(screen.queryByRole("heading", { level: 4 })).toBeNull();
    expect(screen.getByRole("button", { name: "Add account" })).toBeTruthy();
  });

  it("in Signatures and in Privacy (card titles)", () => {
    render(SignaturesSettings);
    section("Signatures");
    section("Default signature");
    cleanup();
    render(PrivacySettings);
    section("Senders");
    section("Local data");
    section("Contacts");
  });
});

describe("Privacy and security", () => {
  it("does not open with an empty list: without trusted senders it is one line", () => {
    render(PrivacySettings);
    expect(screen.getByText("No trusted senders").closest(".srow")?.textContent).toContain("Remote images");
    expect(screen.queryByRole("searchbox")).toBeNull();
  });
});

describe("row help stays in its row", () => {
  it("the shortcut list hint is part of the Keyboard row", () => {
    render(GeneralSettings);
    const key = screen.getAllByText("?", { selector: "kbd" })[0];
    expect(key.closest(".srow")?.textContent).toContain("Keyboard");
  });
});

describe("Optimize signatures says what it does", () => {
  it("in visible text, not only in a tooltip", () => {
    render(SignaturesSettings);
    expect(screen.getByText(/^Embeds the images signatures load from the internet/)).toBeTruthy();
  });
});
