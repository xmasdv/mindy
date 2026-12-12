// @vitest-environment happy-dom
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { mail } from "#lib/store.svelte";
import { theme } from "#lib/theme.svelte";
import { live, refOfRow, resetStore, rowKey } from "#lib/test-support";
import type { Account, MessageDetail } from "#lib/types";
import Reader from "./Reader.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;

function detailFor(uid: number, html: string, text = "Plain text body"): MessageDetail {
  return {
    accountId: "a",
    folder: "INBOX",
    uidValidity: 1,
    uid,
    subject: `Subject ${uid}`,
    from: [{ name: "Alan", email: "alan@example.org" }],
    to: [],
    cc: [],
    replyTo: [],
    date: null,
    messageId: `<m${uid}@x>`,
    references: [],
    html,
    text,
    attachments: [],
    remoteImages: "none",
  } as unknown as MessageDetail;
}

function open(uid: number, html: string, text = "Plain text body") {
  mail.accounts.items = [account];
  mail.list.current = { accountId: "a", folder: "INBOX" };
  const row = live("a", "INBOX", uid, 1, { seen: true, subject: `Subject ${uid}` });
  mail.list.messages = [row];
  mail.reader.openKey = rowKey(row);
  mail.reader.openRef = refOfRow(row);
  mail.reader.detail = detailFor(uid, html, text);
}

beforeEach(() => {
  localStorage.clear();
  resetStore(mail);
  theme.set("dark");
  theme.setDarkMessages(true);
});

describe("Reader dark-mode message toggle", () => {
  it("shows the per-message sun toggle in dark theme, switches between dark and original colours, and resets on message change", async () => {
    const user = userEvent.setup();
    const html = '<div style="background-color:#ffffff;color:#111111">Branded mail</div>';
    open(10, html);

    const { container, unmount } = render(Reader);
    const toggle = screen.getByRole("button", { name: "Show original colours" });
    expect(toggle.getAttribute("aria-pressed")).toBe("false");
    expect(toggle.hasAttribute("data-tauri-drag-region")).toBe(false);

    const iframe = () => container.querySelector("iframe")!;
    expect(iframe().getAttribute("srcdoc")).toContain('<meta name="color-scheme" content="dark">');
    expect(container.querySelector(".body")?.classList.contains("light-sheet")).toBe(false);

    await user.click(toggle);
    expect(toggle.getAttribute("aria-pressed")).toBe("true");
    expect(iframe().getAttribute("srcdoc")).toContain('<meta name="color-scheme" content="light">');
    expect(iframe().getAttribute("srcdoc")).toContain(`<body>${html}</body>`);
    expect(container.querySelector(".body")?.classList.contains("light-sheet")).toBe(true);

    // Switching to another message resets the per-message override back to dark mode.
    open(11, '<div style="background-color:#ffffff;color:#222222">Next mail</div>');
    await tick();
    expect(toggle.getAttribute("aria-pressed")).toBe("false");
    expect(iframe().getAttribute("srcdoc")).toContain('<meta name="color-scheme" content="dark">');
    expect(container.querySelector(".body")?.classList.contains("light-sheet")).toBe(false);
    unmount();
  });

  it("hides the toggle in light and Brisa themes", () => {
    open(12, "<p>Hello</p>");

    theme.set("light");
    const light = render(Reader);
    expect(screen.queryByRole("button", { name: "Show original colours" })).toBeNull();
    light.unmount();

    theme.set("brisa");
    const brisa = render(Reader);
    expect(screen.queryByRole("button", { name: "Show original colours" })).toBeNull();
    brisa.unmount();
  });

  it("renders plain-text messages on the dark canvas when darkMessages is on, and on the light sheet when off", async () => {
    open(13, "", "Plain text only email");
    const { container, unmount } = render(Reader);

    expect(container.querySelector(".plain")?.textContent).toBe("Plain text only email");
    expect(container.querySelector(".body")?.classList.contains("light-sheet")).toBe(false);

    theme.setDarkMessages(false);
    await tick();
    expect(container.querySelector(".body")?.classList.contains("light-sheet")).toBe(true);
    unmount();
  });
});
