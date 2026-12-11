// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { emptyDraft } from "#lib/format";
import { mail } from "#lib/store.svelte";
import { toasts } from "#lib/toast.svelte";
import { live, refOfRow, resetStore, rowKey } from "#lib/test-support";
import type { Account, MessageDetail } from "#lib/types";
import Composer from "./Composer.svelte";
import Reader from "./Reader.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;
const second = { id: "b", email: "bo@example.com", username: "bo@example.com", displayName: "" } as Account;
const detail = {
  accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3, subject: "Plan", from: [{ name: "Alan", email: "alan@example.org" }], to: [], cc: [], replyTo: [],
  date: null, messageId: "<m@x>", references: [], html: "<p>Hi there</p>", text: "Hi there", attachments: [{ index: 0, filename: "plan.pdf", contentType: "application/pdf", size: 2048 }], remoteImages: "none",
} as unknown as MessageDetail;

beforeEach(() => {
  vi.restoreAllMocks();
  resetStore(mail);
  mail.inlineCloser = null;
  mail.accounts = [account];
  mail.current = { accountId: "a", folder: "INBOX" };
  mail.messages = [live("a", "INBOX", 3, 1, { seen: true, subject: "Plan" })];
  mail.openKey = rowKey(mail.messages[0]);
  mail.openRef = refOfRow(mail.messages[0]);
  mail.detail = detail;
  mail.signatures = [];
  mail.signatureDefaults = {};
  mail.signatureReplyDefaults = {};
  vi.spyOn(mail, "ensureSignatures").mockResolvedValue(undefined as never);
  vi.spyOn(api, "listIdentities").mockResolvedValue([]);
  vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: null, previousRemoved: false });
});
afterEach(cleanup);

describe("modal composer", () => {
  it("is a dialog named by its title, with Send and Discard in the footer and Attach beside the formatting tools", async () => {
    render(Composer, { draft: emptyDraft("a") });
    await tick();
    const dialog = await screen.findByRole("dialog", { name: "New message", hidden: true });
    const footer = dialog.querySelector("footer")!;
    expect(within(footer).getByRole("button", { name: "Send", hidden: true })).toBeTruthy();
    expect(within(footer).getByRole("button", { name: "Discard", hidden: true })).toBeTruthy();
    expect(within(footer).queryByRole("button", { name: "Attach", hidden: true })).toBeNull();
    const tools = await within(dialog).findByRole("toolbar", { name: "Formatting", hidden: true });
    expect(within(tools).getByRole("button", { name: "Attach", hidden: true })).toBeTruthy();
    expect(within(dialog).queryByText(/Identity|Identidad/)).toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Open in window", hidden: true })).toBeNull();
  });

  it("shows the From line only when there is a choice", async () => {
    const view = render(Composer, { draft: emptyDraft("a") });
    await tick();
    expect(screen.queryByText("From")).toBeNull();
    view.unmount();
    mail.accounts = [account, second];
    render(Composer, { draft: emptyDraft("a") });
    await tick();
    expect(screen.getByText("From")).toBeTruthy();
  });

  it("starts from the default signature of its mode (new vs reply)", async () => {
    mail.signatures = [{ id: "n", name: "New sig", html: "<p>SIG-NEW</p>" }, { id: "r", name: "Reply sig", html: "<p>SIG-REPLY</p>" }];
    mail.signatureDefaults = { a: "n" };
    mail.signatureReplyDefaults = { a: "r" };
    const view = render(Composer, { draft: emptyDraft("a") });
    const body = async () => (await screen.findByRole("textbox", { name: "Message body", hidden: true })).textContent;
    expect(await body()).toContain("SIG-NEW");
    view.unmount();
    render(Composer, { draft: { ...emptyDraft("a"), mode: "reply" } });
    const text = await body();
    expect(text).toContain("SIG-REPLY");
    expect(text).not.toContain("SIG-NEW");
  });
});

describe("inline reply in the reader", () => {
  async function reply() {
    const user = userEvent.setup();
    const view = render(Reader);
    mail.startCompose("reply");
    await tick();
    const region = await screen.findByRole("region", { name: "Reply" });
    return { user, region, ...view };
  }

  it("is hosted by the reader, which hides the original's header and message toolbar while replying", async () => {
    const { container, region } = await reply();
    expect(container.contains(region)).toBe(true);
    expect(screen.queryByRole("heading", { name: "Plan" })).toBeNull();
    expect(screen.queryByRole("list", { name: "Attachments" })).toBeNull();
    const actions = container.querySelector("[role=toolbar][aria-label=\"Message actions\"]")!;
    expect(actions.hasAttribute("hidden")).toBe(true);
  });

  it("the command bar takes the toolbar's place with the reply commands", async () => {
    await reply();
    const bar = await screen.findByRole("toolbar", { name: "Compose commands" });
    for (const name of ["Send", "Attach", "Signature", "Format", "More actions", "Discard"]) {
      expect(within(bar).getByRole("button", { name })).toBeTruthy();
    }
    expect(document.querySelector(".cmd-slot")?.contains(bar)).toBe(true);
  });

  it("the formatting toolbar is toggled from the command bar", async () => {
    const { user } = await reply();
    const toggle = await screen.findByRole("button", { name: "Format" });
    expect(toggle.getAttribute("aria-pressed")).toBe("false");
    expect(screen.queryByRole("toolbar", { name: "Formatting" })).toBeNull();
    await user.click(toggle);
    expect(toggle.getAttribute("aria-pressed")).toBe("true");
    expect(await screen.findByRole("toolbar", { name: "Formatting" })).toBeTruthy();
  });

  it("is flush: no card header or footer, no close button, no modal", async () => {
    const { region } = await reply();
    expect(region.querySelector("header, footer")).toBeNull();
    expect(within(region).queryByRole("button", { name: "Close" })).toBeNull();
    expect(document.querySelector("dialog")).toBeNull();
    expect(await within(region).findByRole("textbox", { name: "Message body" })).toBeTruthy();
  });

  it("has a heading-less subject input and one chip row per recipient field (Cc and Bcc on demand)", async () => {
    const { user, region } = await reply();
    expect(within(region).getByRole("textbox", { name: "Subject" })).toBeTruthy();
    expect(within(region).getByRole("combobox", { name: "To" })).toBeTruthy();
    expect(within(region).queryByRole("combobox", { name: "Cc" })).toBeNull();
    expect(within(region).queryByRole("combobox", { name: "Bcc" })).toBeNull();
    await user.click(within(region).getByRole("button", { name: "Bcc" }));
    expect(within(region).getByRole("combobox", { name: "Bcc" })).toBeTruthy();
  });

  it("collapses the original and expands it with Show all", async () => {
    const { user, region } = await reply();
    const original = within(region).getByRole("region", { name: "Original message" });
    expect(original.textContent).toContain("Original message from Alan");
    const toggle = within(original).getByRole("button", { name: "Show all" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(original.querySelector(".clamp")?.textContent).toBe("Hi there");
    await user.click(toggle);
    expect(within(original).getByRole("button", { name: "Show less" }).getAttribute("aria-expanded")).toBe("true");
    expect(original.querySelector("iframe")).not.toBeNull();
    expect(original.querySelector(".clamp")).toBeNull();
  });

  it("offers Open in window (inline only), which moves the same draft to the modal", async () => {
    const { user } = await reply();
    const pop = vi.spyOn(mail, "popOutCompose");
    await user.click(await screen.findByRole("button", { name: "More actions" }));
    await user.click(await screen.findByRole("menuitem", { name: "Open in window" }));
    await vi.waitFor(() => expect(pop).toHaveBeenCalledOnce());
    expect(mail.composeInline).toBe(false);
    expect(mail.compose?.inReplyTo).toBe("<m@x>");
  });

  it("Escape closes an untouched inline reply", async () => {
    const { user, region } = await reply();
    await user.click(within(region).getByRole("textbox", { name: "Subject" }));
    await user.keyboard("{Escape}");
    await vi.waitFor(() => expect(mail.compose).toBeNull(), { timeout: 3000 });
  });
});

describe("reader attachment chips", () => {
  it("have a visible Open button besides double-click, and both open the attachment", async () => {
    const open = vi.spyOn(mail, "openAttachment").mockResolvedValue(undefined as never);
    const user = userEvent.setup();
    render(Reader);
    const chip = await screen.findByRole("group", { name: "plan.pdf" });
    await user.click(within(chip).getByRole("button", { name: "Open plan.pdf" }));
    expect(open).toHaveBeenCalledTimes(1);
    await user.dblClick(chip);
    expect(open).toHaveBeenCalledTimes(2);
  });
});

describe("a sent reply during its undo window", () => {
  afterEach(() => vi.useRealTimers());

  async function sendInline() {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    render(Reader);
    mail.startCompose("reply");
    await tick();
    const region = await screen.findByRole("region", { name: "Reply" });
    const sendButton = await vi.waitFor(() => {
      const b = document.querySelector<HTMLButtonElement>(".cmdbar .cmd.primary");
      if (!b || b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    return { send, region };
  }

  it("is not cancelled when the reader goes away (folder switch, dropped row): it goes out and the toast stays", async () => {
    const { send } = await sendInline();
    mail.closeReader();
    await vi.advanceTimersByTimeAsync(1000);
    expect(screen.queryByRole("region", { name: "Reply" })).toBeNull();
    expect(toasts.items.some((t) => /Sending in \d s/.test(t.message))).toBe(true);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(5000);
    expect(send).toHaveBeenCalledTimes(1);
    expect(api.saveDraft).not.toHaveBeenCalled();
  });

  it("opening another message leaves the send alone", async () => {
    const { send } = await sendInline();
    mail.messages = [...mail.messages, live("a", "INBOX", 9, 1, { seen: true })];
    vi.spyOn(api, "getMessage").mockResolvedValue({ ...detail, uid: 9 } as never);
    await mail.open(rowKey(mail.messages[1]));
    expect(mail.openKey).toBe(rowKey(mail.messages[1]));
    await vi.advanceTimersByTimeAsync(5500);
    expect(send).toHaveBeenCalledTimes(1);
  });

  it("the modal composer's Close does not cancel it either; only Undo send does", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    const view = render(Composer, { draft: { ...emptyDraft("a"), to: "x@y.z", subject: "Hi" } });
    const dialog = await screen.findByRole("dialog", { name: "New message", hidden: true });
    const sendButton = await vi.waitFor(() => {
      const b = within(dialog).getByRole("button", { name: "Send", hidden: true }) as HTMLButtonElement;
      if (b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    within(dialog).getByRole("button", { name: "Close", hidden: true }).click();
    await vi.advanceTimersByTimeAsync(0);
    view.unmount();
    await vi.advanceTimersByTimeAsync(5500);
    expect(send).toHaveBeenCalledTimes(1);
  });
});

describe("Send with edits not yet saved", () => {
  afterEach(() => vi.useRealTimers());
  const ref = (uid: number) => ({ accountId: "a", folder: "Drafts", uidValidity: 1, uid });

  async function openModal() {
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    const view = render(Composer, { draft: { ...emptyDraft("a"), to: "x@y.z", subject: "Hi" } });
    const dialog = await screen.findByRole("dialog", { name: "New message", hidden: true });
    const sendButton = await vi.waitFor(() => {
      const b = within(dialog).getByRole("button", { name: "Send", hidden: true }) as HTMLButtonElement;
      if (b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    return { view, dialog, sendButton };
  }

  it("flushes them to Drafts without delaying the send, and the send removes that draft afterwards", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const save = vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: ref(7), previousRemoved: false });
    const del = vi.spyOn(api, "deleteDraft").mockResolvedValue(true);
    const { dialog, sendButton } = await openModal();
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    expect(save).toHaveBeenCalledTimes(1);
    expect((save.mock.calls[0][0] as { subject: string }).subject).toBe("Hi again");
    expect(send).not.toHaveBeenCalled();
    expect(del).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(5500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][4]).toEqual(ref(7));
    expect(del).not.toHaveBeenCalled();
  });

  it("is registered before any await: a save in flight and the composer unmounted at once still send the message", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    let finish!: () => void;
    vi.spyOn(api, "saveDraft").mockImplementation(() => new Promise((resolve) => { finish = () => resolve({ draft: ref(8), previousRemoved: false }); }));
    const { view, dialog, sendButton } = await openModal();
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    await vi.advanceTimersByTimeAsync(4100); // the autosave starts and hangs
    sendButton.click();
    view.unmount();
    expect(toasts.items.some((t) => /Sending in \d s/.test(t.message))).toBe(true);
    await vi.advanceTimersByTimeAsync(5500);
    finish();
    await vi.advanceTimersByTimeAsync(0);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][4]).toEqual(ref(8));
  });
});
