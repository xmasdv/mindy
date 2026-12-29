// @vitest-environment happy-dom
import { render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { formatFullDate } from "#lib/format";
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
    trackersBlocked: 0,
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

describe("Reader header while the body loads (S5)", () => {
  const date = "2026-12-10T09:30:00Z";

  function openRowLoading() {
    mail.accounts.items = [account];
    mail.list.current = { accountId: "a", folder: "INBOX" };
    const row = live("a", "INBOX", 20, 1, { seen: true, subject: "Quarterly plan", from: [{ name: "Alan", email: "alan@example.org" }], date });
    mail.list.messages = [row];
    mail.reader.openKey = rowKey(row);
    mail.reader.openRef = refOfRow(row);
    mail.reader.detail = null;
    mail.reader.detailLoading = true;
  }

  it("shows the list row's sender, subject and date at once, and only the body as a skeleton", () => {
    openRowLoading();

    const { container, unmount } = render(Reader);
    expect(screen.getByRole("heading", { name: "Quarterly plan" })).toBeTruthy();
    expect(container.querySelector(".from-name")?.textContent).toBe("Alan");
    expect(container.querySelector("time")?.textContent).toBe(formatFullDate(date));
    expect(container.querySelector(".loading .skeleton")).not.toBeNull();
    expect(container.querySelector(".recipients-slot")).not.toBeNull();
    expect(container.querySelector("iframe")).toBeNull();
    expect(container.querySelector(".plain")).toBeNull();
    unmount();
  });

  it("fills in recipients and the body when the detail arrives, under the same header", () => {
    const row = live("a", "INBOX", 21, 1, { seen: true, subject: "Subject 21", from: [{ name: "Alan", email: "alan@example.org" }], date });
    mail.accounts.items = [account];
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = [row];
    mail.reader.openKey = rowKey(row);
    mail.reader.openRef = refOfRow(row);
    mail.reader.detail = { ...detailFor(21, "<p>Hi</p>"), to: [{ name: "Ada", email: "ada@example.com" }], date } as MessageDetail;
    mail.reader.detailLoading = false;

    const { container, unmount } = render(Reader);
    expect(screen.getByRole("heading", { name: "Subject 21" })).toBeTruthy();
    expect(container.querySelector(".from-name")?.textContent).toBe("Alan");
    expect(container.querySelector("time")?.textContent).toBe(formatFullDate(date));
    expect(container.querySelector(".recipients dd")?.textContent).toContain("ada@example.com");
    expect(container.querySelector(".loading")).toBeNull();
    expect(container.querySelector("iframe")).not.toBeNull();
    unmount();
  });

  it("shows the saved contact display name and initials in the reader header and recipients live", async () => {
    const { contacts } = await import("#lib/stores/contacts.svelte");
    const row = live("a", "INBOX", 22, 1, {
      seen: true,
      subject: "Cobro",
      from: [{ name: null, email: "lucas@ddv.com.ar" }],
      date,
    });
    mail.accounts.items = [account];
    mail.list.current = { accountId: "a", folder: "INBOX" };
    mail.list.messages = [row];
    mail.reader.openKey = rowKey(row);
    mail.reader.openRef = refOfRow(row);
    mail.reader.detail = {
      ...detailFor(22, "<p>Hola</p>"),
      from: [{ name: null, email: "lucas@ddv.com.ar" }],
      to: [{ name: null, email: "lucas@ddv.com.ar" }],
      date,
    } as MessageDetail;
    mail.reader.detailLoading = false;
    contacts.book = {
      contacts: [
        {
          id: "l1",
          uid: "u-l1",
          displayName: "Lucas San Miguel",
          given: null,
          family: null,
          emails: [{ label: "work", value: "lucas@ddv.com.ar" }],
          phones: [],
          org: null,
          title: null,
          notes: null,
          hasPhoto: false,
          groups: [],
          source: { kind: "local" },
          etag: null,
          readOnly: false,
          favorite: false,
          updated: "2026-12-16T00:00:00Z",
        },
      ],
      groups: [],
      frequency: {},
    };

    const { container, unmount } = render(Reader);
    expect(container.querySelector(".from-name")?.textContent).toBe("Lucas San Miguel");
    expect(container.querySelector(".from-email")?.textContent).toBe("<lucas@ddv.com.ar>");
    expect(container.querySelector(".avatar")?.textContent?.trim()).toBe("LM");
    expect(container.querySelector(".recipients dd")?.textContent).toContain("Lucas San Miguel <lucas@ddv.com.ar>");
    contacts.book = { contacts: [], groups: [], frequency: {} };
    unmount();
  });
});

describe("Reader sender authenticity badge", () => {
  it("renders verified, unverified, via, and spoofed states and hides everything in Junk", async () => {
    mail.accounts.items = [account];
    mail.accounts.folders = {
      a: [
        { path: "INBOX", name: "INBOX", delimiter: "/", role: "inbox", selectable: true },
        { path: "Junk", name: "Junk", delimiter: "/", role: "junk", selectable: true },
      ],
    };
    open(30, "<p>Body</p>");
    mail.reader.detail = {
      ...detailFor(30, "<p>Body</p>"),
      senderState: { kind: "verified", domain: "example.org" },
    };

    const { container, unmount } = render(Reader);
    expect(container.querySelector(".sender-verified")?.getAttribute("title")).toBe(
      "Verified: example.org signed this message",
    );

    mail.reader.detail = {
      ...detailFor(30, "<p>Body</p>"),
      senderState: { kind: "unverified", fromDomain: "example.org" },
    };
    await tick();
    expect(container.querySelector(".sender-warning")?.textContent).toContain(
      "Mindy could not confirm this message comes from example.org",
    );

    mail.reader.detail = {
      ...detailFor(30, "<p>Body</p>"),
      senderState: { kind: "via", fromDomain: "example.org", viaDomain: "sendgrid.net" },
    };
    await tick();
    expect(container.querySelector(".sender-via")?.textContent?.trim()).toBe("via sendgrid.net");

    mail.reader.detail = {
      ...detailFor(30, "<p>Body</p>"),
      senderState: { kind: "spoofed", shown: "bank@bank.com", actual: "evil@x.com" },
    };
    await tick();
    expect(container.querySelector(".sender-spoofed")?.textContent).toContain(
      "The name shows bank@bank.com, but the sender is evil@x.com",
    );

    // Moving the open message into Junk suppresses the badge even if detail holds a state.
    mail.list.current = { accountId: "a", folder: "Junk" };
    const junkRow = live("a", "Junk", 31, 1, { seen: true, subject: "Junk mail" });
    mail.list.messages = [junkRow];
    mail.reader.openKey = rowKey(junkRow);
    mail.reader.openRef = refOfRow(junkRow);
    mail.reader.detail = {
      ...detailFor(31, "<p>Junk</p>"),
      folder: "Junk",
      senderState: { kind: "spoofed", shown: "bank@bank.com", actual: "evil@x.com" },
    };
    await tick();
    expect(container.querySelector(".sender-spoofed")).toBeNull();
    expect(container.querySelector(".sender-warning")).toBeNull();
    expect(container.querySelector(".sender-verified")).toBeNull();
    unmount();
  });
});

describe("Reader tracker notice (#222)", () => {
  function openWith(overrides: Partial<MessageDetail>, folder = "INBOX", role: "inbox" | "junk" = "inbox") {
    mail.accounts.items = [account];
    mail.accounts.folders = {
      a: [{ path: folder, name: folder, delimiter: "/", role, selectable: true }],
    };
    mail.list.current = { accountId: "a", folder };
    const row = live("a", folder, 40, 1, { seen: true, subject: "Weekly digest" });
    mail.list.messages = [row];
    mail.reader.openKey = rowKey(row);
    mail.reader.openRef = refOfRow(row);
    mail.reader.detail = { ...detailFor(40, "<p>Body</p>"), folder, ...overrides };
  }

  it("renders no tracker note when trackersBlocked is 0", () => {
    openWith({ remoteImages: "blocked", trackersBlocked: 0 });
    const { container, unmount } = render(Reader);
    expect(container.querySelector(".tracker-note")).toBeNull();
    expect(screen.queryByText(/tracker/i)).toBeNull();
    unmount();
  });

  it("shows the singular and plural blocked tracker notes with role=status and no button", async () => {
    openWith({ remoteImages: "blocked", trackersBlocked: 1 });
    const { container, unmount } = render(Reader);
    const note = container.querySelector(".tracker-note");
    expect(note).not.toBeNull();
    expect(note?.getAttribute("role")).toBe("status");
    expect(note?.textContent?.trim()).toBe("Mindy blocked 1 tracker in this message.");
    expect(note?.querySelector("button")).toBeNull();

    mail.reader.detail = { ...mail.reader.detail!, trackersBlocked: 2 };
    await tick();
    expect(container.querySelector(".tracker-note")?.textContent?.trim()).toBe(
      "Mindy blocked 2 trackers in this message.",
    );
    unmount();
  });

  it("shows the still-blocked text when remote images are shown, including tracker-only messages", async () => {
    openWith({ remoteImages: "shown", trackersBlocked: 1 });
    const { container, unmount } = render(Reader);
    expect(container.querySelector(".tracker-note")?.textContent?.trim()).toBe(
      "Showing images. 1 tracker stays blocked.",
    );

    mail.reader.detail = { ...mail.reader.detail!, trackersBlocked: 3 };
    await tick();
    expect(container.querySelector(".tracker-note")?.textContent?.trim()).toBe(
      "Showing images. 3 trackers stay blocked.",
    );
    unmount();
  });

  it("never claims images are shown in the Junk folder", () => {
    openWith({ remoteImages: "shown", trackersBlocked: 2 }, "Junk", "junk");
    const { container, unmount } = render(Reader);
    expect(container.querySelector(".tracker-note")?.textContent?.trim()).toBe(
      "Mindy blocked 2 trackers in this message.",
    );
    unmount();
  });
});

/** happy-dom has no layout: give elements a fixed bar and button width, and return a restore function. */
function stubLayout(barWidth: number, buttonWidth: number): () => void {
  const saved = {
    clientWidth: Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth"),
    offsetWidth: Object.getOwnPropertyDescriptor(HTMLElement.prototype, "offsetWidth"),
  };
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => barWidth });
  Object.defineProperty(HTMLElement.prototype, "offsetWidth", { configurable: true, get: () => buttonWidth });
  return () => {
    for (const [key, descriptor] of Object.entries(saved)) {
      if (descriptor) Object.defineProperty(HTMLElement.prototype, key, descriptor);
      else delete (HTMLElement.prototype as unknown as Record<string, unknown>)[key];
    }
  };
}

describe("Reader toolbar actions", () => {
  let restoreLayout: (() => void) | null = null;
  afterEach(() => {
    restoreLayout?.();
    restoreLayout = null;
  });

  it("keeps three everyday actions on the bar and every other one in More actions", async () => {
    const user = userEvent.setup();
    open(40, "<p>Hi</p>");
    render(Reader);
    const toolbar = screen.getByRole("toolbar", { name: "Message actions" });
    for (const name of ["Reply", "Archive", "Delete"]) expect(within(toolbar).getByRole("button", { name })).toBeTruthy();
    await user.click(within(toolbar).getByRole("button", { name: "More actions" }));
    for (const name of [
      "Mark", "Reply all", "Forward", "Move to folder", "Report spam", "Print / Save PDF", "Export .eml", "Show original",
      "Block sender", "Move all from this sender…", "Delete all from this sender",
    ]) {
      expect(screen.getByRole("menuitem", { name })).toBeTruthy();
      expect(within(toolbar).queryByRole("button", { name })).toBeNull();
    }
  });

  it("toggles show original from More actions", async () => {
    const user = userEvent.setup();
    open(41, "<p>Hi</p>");
    render(Reader);
    await user.click(screen.getByRole("button", { name: "More actions" }));
    await user.click(screen.getByRole("menuitem", { name: "Show original" }));
    await user.click(screen.getByRole("button", { name: "More actions" }));
    expect(screen.queryByRole("menuitem", { name: "Show original" })).toBeNull();
  });

  it("folds the lowest-priority actions into More actions when the measured bar is narrow", async () => {
    const user = userEvent.setup();
    restoreLayout = stubLayout(420, 42);
    open(42, "<p>Hi</p>");
    render(Reader);
    // Reply is first in priority and stays; Show original is last and folds first.
    expect(screen.getByRole("button", { name: "Reply" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Show original" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "More actions" }));
    expect(screen.getByRole("menuitem", { name: "Show original" })).toBeTruthy();
  });
});
