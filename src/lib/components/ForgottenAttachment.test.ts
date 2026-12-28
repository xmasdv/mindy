// @vitest-environment happy-dom
import { cleanup, render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { takeHandoff } from "#lib/compose-handoff";
import { emptyDraft, replyDraft } from "#lib/format";
import { saveForgottenAttachmentCheck } from "#lib/forgotten-attachment";
import { mail } from "#lib/store.svelte";
import { toasts } from "#lib/toast.svelte";
import { live, refOfRow, resetStore, rowKey } from "#lib/test-support";
import type { Account, MessageDetail } from "#lib/types";
import ComposerTestHost from "./ComposerTestHost.svelte";
import Reader from "./Reader.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;
const detail = {
  accountId: "a",
  folder: "INBOX",
  uidValidity: 1,
  uid: 3,
  subject: "Quarterly report",
  from: [{ name: "Alan", email: "alan@example.org" }],
  to: [{ name: "Ada", email: "ada@example.com" }],
  cc: [],
  replyTo: [],
  date: "2026-12-28T09:00:00Z",
  messageId: "<m@x>",
  references: [],
  html: "<p>Please see attached the previous report.</p>",
  text: "Please see attached the previous report.",
  attachments: [],
  remoteImages: "none",
} as unknown as MessageDetail;

beforeEach(() => {
  vi.restoreAllMocks();
  saveForgottenAttachmentCheck(true);
  takeHandoff();
  toasts.items.splice(0);
  resetStore(mail);
  mail.composer.setInlineCloser(null);
  mail.accounts.items = [account];
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.list.messages = [live("a", "INBOX", 3, 1, { seen: true, subject: "Quarterly report" })];
  mail.reader.openKey = rowKey(mail.list.messages[0]);
  mail.reader.openRef = refOfRow(mail.list.messages[0]);
  mail.reader.detail = detail;
  mail.prefs.signatures = [];
  mail.prefs.signatureDefaults = {};
  mail.prefs.signatureReplyDefaults = {};
  mail.prefs.forgottenAttachmentCheck = true;
  vi.spyOn(mail, "ensureSignatures").mockResolvedValue(undefined as never);
  vi.spyOn(api, "listIdentities").mockResolvedValue([]);
  vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: null, previousRemoved: false });
  vi.spyOn(api, "sendMessage").mockResolvedValue(undefined as never);
});

afterEach(() => {
  saveForgottenAttachmentCheck(true);
  cleanup();
});

describe("forgotten-attachment prompt in Compose and inline Reply", () => {
  it("prompts once with Add attachment and Send anyway in Compose, and sends on Send anyway", async () => {
    const user = userEvent.setup();
    const draft = { ...emptyDraft("a"), to: "alan@example.org", subject: "Invoice", initialBody: "Please see attached the invoice." };
    render(ComposerTestHost, { draft });
    await screen.findByRole("textbox", { name: "Message body", hidden: true });
    await tick();

    await user.click(screen.getByRole("button", { name: "Send", hidden: true }));
    await tick();

    const dialog = screen.getByRole("alertdialog", { name: "Forgot an attachment?", hidden: true });
    expect(dialog.textContent).toContain("Your message mentions an attachment, but no files are attached.");
    expect(screen.getByRole("button", { name: "Add attachment", hidden: true })).toBeTruthy();
    const sendAnyway = screen.getByRole("button", { name: "Send anyway", hidden: true });
    expect(sendAnyway).toBeTruthy();

    await user.click(sendAnyway);
    await tick();
    expect(screen.queryByRole("alertdialog", { name: "Forgot an attachment?", hidden: true })).toBeNull();
  });

  it("opens the attachment picker when clicking Add attachment from the prompt", async () => {
    const user = userEvent.setup();
    const pick = vi.spyOn(api, "pickAttachments").mockResolvedValue([{ path: "/tmp/invoice.pdf", name: "invoice.pdf", size: 1200 }]);
    const draft = { ...emptyDraft("a"), to: "alan@example.org", subject: "Factura", initialBody: "Te adjunto la factura." };
    render(ComposerTestHost, { draft });
    await screen.findByRole("textbox", { name: "Message body", hidden: true });
    await tick();

    await user.click(screen.getByRole("button", { name: "Send", hidden: true }));
    await tick();

    await user.click(screen.getByRole("button", { name: "Add attachment", hidden: true }));
    await tick();
    expect(pick).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("alertdialog", { name: "Forgot an attachment?", hidden: true })).toBeNull();

    // Now that an attachment is present, pressing Send does not prompt again.
    await user.click(screen.getByRole("button", { name: "Send", hidden: true }));
    await tick();
    expect(screen.queryByRole("alertdialog", { name: "Forgot an attachment?", hidden: true })).toBeNull();
  });

  it("skips the prompt when the setting is disabled", async () => {
    const user = userEvent.setup();
    saveForgottenAttachmentCheck(false);
    const draft = { ...emptyDraft("a"), to: "alan@example.org", subject: "Invoice", initialBody: "Please see attached." };
    render(ComposerTestHost, { draft });
    await screen.findByRole("textbox", { name: "Message body", hidden: true });
    await tick();

    await user.click(screen.getByRole("button", { name: "Send", hidden: true }));
    await tick();
    expect(screen.queryByRole("alertdialog", { name: "Forgot an attachment?", hidden: true })).toBeNull();
  });

  it("ignores quoted reply text in inline Reply so replying to an email mentioning 'attached' does not false-positive", async () => {
    const user = userEvent.setup();
    render(Reader);
    mail.composer.draft = {
      ...replyDraft(account, detail, false),
      initialBody: "Thanks, received!",
    };
    await tick();

    await screen.findByRole("textbox", { name: "Message body", hidden: true });
    await tick();

    await user.click(screen.getByRole("button", { name: "Send", hidden: true }));
    await tick();
    expect(screen.queryByRole("alertdialog", { name: "Forgot an attachment?", hidden: true })).toBeNull();
  });
});
