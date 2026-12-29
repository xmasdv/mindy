// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import * as composeWindows from "#lib/compose-windows";
import { takeHandoff } from "#lib/compose-handoff";
import { emptyDraft, type ComposeDraft } from "#lib/format";
import { isSendBusy } from "#lib/pending-send";
import { UNDO_SEND_MS } from "#lib/undo-send";
import { claimSend, isSendPending } from "#lib/pending-registry";
import { mail } from "#lib/store.svelte";
import { toasts } from "#lib/toast.svelte";
import { live, refOfRow, resetStore, rowKey } from "#lib/test-support";
import type { Account, MessageDetail } from "#lib/types";
import ComposerTestHost from "./ComposerTestHost.svelte";
import Reader from "./Reader.svelte";
import Toasts from "./Toasts.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const account = { id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account;
const second = { id: "b", email: "bo@example.com", username: "bo@example.com", displayName: "" } as Account;
const detail = {
  accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3, subject: "Plan", from: [{ name: "Alan", email: "alan@example.org" }], to: [], cc: [], replyTo: [],
  date: null, messageId: "<m@x>", references: [], html: "<p>Hi there</p>", text: "Hi there", attachments: [{ index: 0, filename: "plan.pdf", contentType: "application/pdf", size: 2048 }], remoteImages: "none",
} as unknown as MessageDetail;

let openWindowHandoff: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
  vi.restoreAllMocks();
  takeHandoff();
  toasts.items.splice(0);
  resetStore(mail);
  mail.composer.setInlineCloser(null);
  mail.accounts.items = [account];
  mail.list.current = { accountId: "a", folder: "INBOX" };
  mail.list.messages = [live("a", "INBOX", 3, 1, { seen: true, subject: "Plan" })];
  mail.reader.openKey = rowKey(mail.list.messages[0]);
  mail.reader.openRef = refOfRow(mail.list.messages[0]);
  mail.reader.detail = detail;
  mail.prefs.signatures = [];
  mail.prefs.signatureDefaults = {};
  mail.prefs.signatureReplyDefaults = {};
  vi.spyOn(mail, "ensureSignatures").mockResolvedValue(undefined as never);
  vi.spyOn(api, "listIdentities").mockResolvedValue([]);
  vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: null, previousRemoved: false });
  openWindowHandoff = vi.spyOn(composeWindows, "openComposeWithHandoff").mockResolvedValue("compose-1");
});
afterEach(cleanup);

describe("window composer form", () => {
  it("has Send and Discard in the footer and Attach beside the formatting tools", async () => {
    render(ComposerTestHost, { draft: emptyDraft("a") });
    await tick();
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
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
    const view = render(ComposerTestHost, { draft: emptyDraft("a") });
    await tick();
    expect(screen.queryByText("From")).toBeNull();
    view.unmount();
    mail.accounts.items = [account, second];
    render(ComposerTestHost, { draft: emptyDraft("a") });
    await tick();
    expect(screen.getByText("From")).toBeTruthy();
  });

  it("starts from the default signature of its mode (new vs reply)", async () => {
    mail.prefs.signatures = [{ id: "n", name: "New sig", html: "<p>SIG-NEW</p>" }, { id: "r", name: "Reply sig", html: "<p>SIG-REPLY</p>" }];
    mail.prefs.signatureDefaults = { a: "n" };
    mail.prefs.signatureReplyDefaults = { a: "r" };
    const view = render(ComposerTestHost, { draft: emptyDraft("a") });
    const body = async () => (await screen.findByRole("textbox", { name: "Message body", hidden: true })).textContent;
    expect(await body()).toContain("SIG-NEW");
    view.unmount();
    render(ComposerTestHost, { draft: { ...emptyDraft("a"), mode: "reply" } });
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

  it("offers Open in window (inline only), which hands full state to a compose window and closes inline only after ACK", async () => {
    const { user } = await reply();
    const pop = vi.spyOn(mail, "popOutCompose").mockResolvedValue("compose-1");
    await user.click(await screen.findByRole("button", { name: "More actions" }));
    await user.click(await screen.findByRole("menuitem", { name: "Open in window" }));
    await vi.waitFor(() => expect(pop).toHaveBeenCalledOnce());
    const [handedDraft, handedState] = pop.mock.calls[0];
    expect(handedDraft.inReplyTo).toBe("<m@x>");
    expect(handedState.html).toBeTruthy();
    expect(mail.composer.draft).toBeNull();
    expect(mail.composer.inlineOpen).toBe(false);
  });

  it("keeps the inline reply open when Open in window is not acknowledged", async () => {
    const { user, region } = await reply();
    vi.spyOn(mail, "popOutCompose").mockRejectedValue(new Error("The compose window did not acknowledge the handoff."));
    await user.click(await screen.findByRole("button", { name: "More actions" }));
    await user.click(await screen.findByRole("menuitem", { name: "Open in window" }));
    await vi.waitFor(() => expect(toasts.items.some((toast) => toast.kind === "error")).toBe(true));
    expect(mail.composer.inlineOpen).toBe(true);
    expect(mail.composer.draft?.inReplyTo).toBe("<m@x>");
    expect(within(region).getByRole("textbox", { name: "Subject" })).toBeTruthy();
  });

  it("stops inline autosave before pop-out handoff so the inline draft never saves after popOut begins", async () => {
    const saveDraft = vi.spyOn(api, "saveDraft").mockResolvedValue({
      draft: { accountId: "a", folder: "Drafts", uidValidity: 1, uid: 77 },
      previousRemoved: false,
    });
    let resolvePop!: (label: string) => void;
    const pop = vi.spyOn(mail, "popOutCompose").mockImplementation(
      () => new Promise<string>((resolve) => { resolvePop = resolve; }),
    );
    const { region } = await reply();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    try {
      const subject = within(region).getByRole("textbox", { name: "Subject" });
      await fireEvent.input(subject, { target: { value: "Re: Plan edited" } });

      await fireEvent.click(await screen.findByRole("button", { name: "More actions" }));
      await fireEvent.click(await screen.findByRole("menuitem", { name: "Open in window" }));
      await vi.waitFor(() => expect(pop).toHaveBeenCalledOnce());

      await vi.advanceTimersByTimeAsync(5000);
      expect(saveDraft).not.toHaveBeenCalled();

      resolvePop("compose-1");
      await vi.waitFor(() => expect(mail.composer.inlineOpen).toBe(false));
      await vi.advanceTimersByTimeAsync(5000);
      expect(saveDraft).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("re-arms inline autosave when pop-out fails with unsaved edits", async () => {
    const saveDraft = vi.spyOn(api, "saveDraft").mockResolvedValue({
      draft: { accountId: "a", folder: "Drafts", uidValidity: 1, uid: 78 },
      previousRemoved: false,
    });
    vi.spyOn(mail, "popOutCompose").mockRejectedValue(new Error("Window failed"));
    const { region } = await reply();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    try {
      const subject = within(region).getByRole("textbox", { name: "Subject" });
      await fireEvent.input(subject, { target: { value: "Re: Plan edited" } });

      await fireEvent.click(await screen.findByRole("button", { name: "More actions" }));
      await fireEvent.click(await screen.findByRole("menuitem", { name: "Open in window" }));
      await vi.waitFor(() => expect(toasts.items.some((toast) => toast.kind === "error")).toBe(true));

      expect(saveDraft).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(4500);
      await vi.waitFor(() => expect(saveDraft).toHaveBeenCalledOnce());
    } finally {
      vi.useRealTimers();
    }
  });

  it("Escape closes an untouched inline reply", async () => {
    const { user, region } = await reply();
    await user.click(within(region).getByRole("textbox", { name: "Subject" }));
    await user.keyboard("{Escape}");
    await vi.waitFor(() => expect(mail.composer.draft).toBeNull(), { timeout: 3000 });
  });

  it("Escape in the body closes the reply although the editor marks the key as handled", async () => {
    const { region } = await reply();
    const body = await within(region).findByRole("textbox", { name: "Message body" });
    body.addEventListener("keydown", (e) => e.preventDefault());
    await fireEvent.keyDown(body, { key: "Escape" });
    await vi.waitFor(() => expect(mail.composer.draft).toBeNull(), { timeout: 3000 });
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

const draftAt = (uid: number) => ({ accountId: "a", folder: "Drafts", uidValidity: 1, uid });

/** A new message ready to send, on screen with the page's toasts. Fake timers start once it is ready. */
async function openModal(draft: Partial<ComposeDraft> = {}) {
  const full = { ...emptyDraft("a"), to: "x@y.z", subject: "Hi", ...draft };
  vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
  let closed = false;
  const view = render(ComposerTestHost, { draft: full, onClose: () => { closed = true; } });
  render(Toasts);
  const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
  const sendButton = await vi.waitFor(() => {
    const b = within(dialog).getByRole("button", { name: "Send", hidden: true }) as HTMLButtonElement;
    if (b.disabled) throw new Error("not ready");
    return b;
  }, { timeout: 3000 });
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
  return { view, dialog, sendButton, isClosed: () => closed };
}

const subjectOf = (dialog: HTMLElement) => within(dialog).getByLabelText("Subject") as HTMLInputElement;

describe("instant send: the composer closes at once and the send runs in the background", () => {
  afterEach(() => vi.useRealTimers());

  // S1: validation runs first; a valid Send closes the composer before any network wait.
  it("S1: Send closes the composer at once, while an autosave is hanging and the send has not started", async () => {
    let finish!: () => void;
    const save = vi.spyOn(api, "saveDraft").mockImplementation(() => new Promise((resolve) => { finish = () => resolve({ draft: null, previousRemoved: false }); }));
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const { dialog, sendButton, isClosed } = await openModal();
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    await vi.advanceTimersByTimeAsync(4100);
    expect(save).toHaveBeenCalledTimes(1);
    sendButton.click();
    expect(isClosed()).toBe(true);
    await tick();
    expect(send).not.toHaveBeenCalled();
    finish();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).toHaveBeenCalledTimes(1);
  });

  it("S1: Ctrl+Enter closes the composer at once in the same way", async () => {
    let finish!: () => void;
    vi.spyOn(api, "saveDraft").mockImplementation(() => new Promise((resolve) => { finish = () => resolve({ draft: null, previousRemoved: false }); }));
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const { dialog, isClosed } = await openModal();
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    await vi.advanceTimersByTimeAsync(4100);
    await fireEvent.keyDown(subjectOf(dialog), { key: "Enter", ctrlKey: true });
    expect(isClosed()).toBe(true);
    finish();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).toHaveBeenCalledTimes(1);
  });

  it("plain Enter in To or Subject never sends", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const { dialog, isClosed } = await openModal();
    // fireEvent returns false when the default action (submitting the form) was prevented.
    expect(await fireEvent.keyDown(subjectOf(dialog), { key: "Enter" })).toBe(false);
    expect(await fireEvent.keyDown(within(dialog).getByRole("combobox", { name: "To", hidden: true }), { key: "Enter" })).toBe(false);
    expect(isClosed()).toBe(false);
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).not.toHaveBeenCalled();
  });

  it("S1: an invalid recipient keeps the composer open and names the address; nothing is sent", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const { dialog, sendButton, isClosed } = await openModal({ to: "bad-address" });
    sendButton.click();
    await tick();
    expect(isClosed()).toBe(false);
    expect(within(dialog).getByRole("alert", { hidden: true }).textContent).toContain("bad-address");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).not.toHaveBeenCalled();
  });

  it("S1: a missing recipient keeps the composer open with its error", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const { dialog, sendButton, isClosed } = await openModal({ to: "" });
    sendButton.click();
    await tick();
    expect(isClosed()).toBe(false);
    expect(within(dialog).getByRole("alert", { hidden: true }).textContent).toContain("Add at least one recipient.");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).not.toHaveBeenCalled();
  });

  it("S1: attachments over the size limit keep the composer open with the limit error, via Ctrl+Enter", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    // Over the limit the Send button is disabled, so the editor (not the button) is what this waits for.
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    let closed = false;
    render(ComposerTestHost, {
      draft: { ...emptyDraft("a"), to: "x@y.z", subject: "Hi", forward: { ref: draftAt(4), attachments: [{ index: 0, filename: "big.bin", size: 26 * 1024 * 1024 }] } },
      onClose: () => { closed = true; },
    });
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    await screen.findByRole("textbox", { name: "Message body", hidden: true });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    await fireEvent.keyDown(subjectOf(dialog), { key: "Enter", ctrlKey: true });
    await tick();
    expect(closed).toBe(false);
    expect(within(dialog).getByRole("alert", { hidden: true }).textContent).toContain("the limit is 25 MB");
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).not.toHaveBeenCalled();
  });

  it("S1: an inline reply closes at once when Send is pressed, and the reader keeps no composer", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    render(Reader);
    mail.startCompose("reply");
    await tick();
    await screen.findByRole("region", { name: "Reply" });
    const sendButton = await vi.waitFor(() => {
      const b = document.querySelector<HTMLButtonElement>(".cmdbar .cmd.primary");
      if (!b || b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    sendButton.click();
    await tick();
    expect(screen.queryByRole("region", { name: "Reply" })).toBeNull();
    expect(mail.composer.draft).toBeNull();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).toHaveBeenCalledTimes(1);
  });

  // S2: the only UI after Send is one small undo pill for the undo window.
  it("S2: after Send the only UI is one small Sending… pill with Undo, for the undo window: no spinner, no close button", async () => {
    vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const { sendButton, isClosed } = await openModal();
    sendButton.click();
    await tick();
    expect(isClosed()).toBe(true);
    const toastArea = document.querySelector(".toasts")!;
    expect(toastArea.textContent).toContain("Sending…");
    expect(within(toastArea as HTMLElement).getByRole("button", { name: "Undo" })).toBeTruthy();
    expect(toastArea.querySelectorAll("button")).toHaveLength(1);
    expect(document.querySelector(".spinner")).toBeNull();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS - 100);
    expect(toasts.items.some((t) => t.action?.label === "Undo")).toBe(true);
    await vi.advanceTimersByTimeAsync(200);
    expect(toasts.items.some((t) => t.action?.label === "Undo")).toBe(false);
  });

  // S3: the send waits in the background for the autosave in flight, then passes the draft that save returned.
  it("S3: an autosave in flight when Send is clicked finishes in the background; the send passes the DraftRef it returned and no second save runs", async () => {
    let finish!: () => void;
    const save = vi.spyOn(api, "saveDraft").mockImplementationOnce(() => new Promise((resolve) => {
      finish = () => resolve({ draft: draftAt(7), previousRemoved: true });
    }));
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const { dialog, sendButton, isClosed } = await openModal();
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    await vi.advanceTimersByTimeAsync(4100);
    expect(save).toHaveBeenCalledTimes(1);
    sendButton.click();
    expect(isClosed()).toBe(true);
    await tick();
    finish();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][4]).toEqual(draftAt(7));
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("S3: an edit still waiting for its autosave starts no save at Send; the message goes from memory", async () => {
    const save = vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: null, previousRemoved: false });
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const { dialog, sendButton } = await openModal();
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    await vi.advanceTimersByTimeAsync(1000);
    sendButton.click();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 1000);
    expect(save).not.toHaveBeenCalled();
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][0]).toMatchObject({ subject: "Hi again" });
    expect(send.mock.calls[0][4]).toBeNull();
  });

  // S4: Undo and failures bring the composer back, whatever its mode.
  it("S4: Undo reopens a compose window with recipients, copies and subject intact, starting no IMAP call", async () => {
    vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const save = vi.spyOn(api, "saveDraft").mockResolvedValueOnce({ draft: draftAt(7), previousRemoved: true });
    const { dialog, sendButton, isClosed } = await openModal({ cc: "c@y.z" });
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    await vi.advanceTimersByTimeAsync(4100);
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again, again" } });
    sendButton.click();
    expect(isClosed()).toBe(true);
    await tick();
    screen.getByRole("button", { name: "Undo" }).click();
    await vi.advanceTimersByTimeAsync(0);
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ to: "x@y.z", cc: "c@y.z", subject: "Hi again, again", mode: "new" }),
      handoff: expect.objectContaining({ saved: draftAt(7) }),
    });
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("S4: Undo on an inline reply brings the reply back inline with its text and subject intact", async () => {
    vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    render(Reader);
    render(Toasts);
    mail.startCompose("reply");
    await tick();
    const region = await screen.findByRole("region", { name: "Reply" });
    await fireEvent.input(within(region).getByRole("textbox", { name: "Subject" }), { target: { value: "Re: Plan, moved" } });
    const sendButton = await vi.waitFor(() => {
      const b = document.querySelector<HTMLButtonElement>(".cmdbar .cmd.primary");
      if (!b || b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    sendButton.click();
    await tick();
    expect(screen.queryByRole("region", { name: "Reply" })).toBeNull();
    screen.getByRole("button", { name: "Undo" }).click();
    await vi.advanceTimersByTimeAsync(0);
    await tick();
    expect(mail.composer.inlineOpen).toBe(true);
    const back = await screen.findByRole("region", { name: "Reply" });
    expect((within(back).getByRole("textbox", { name: "Subject" }) as HTMLInputElement).value).toBe("Re: Plan, moved");
  });

  it("S4: a failed send reopens a compose window with the send.failedReopened error and its content intact", async () => {
    vi.spyOn(mail, "send").mockRejectedValue(new Error("boom"));
    const { dialog, sendButton, isClosed } = await openModal();
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    sendButton.click();
    expect(isClosed()).toBe(true);
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    await vi.advanceTimersByTimeAsync(0);
    expect(toasts.items.some((t) => t.kind === "error" && t.message.startsWith("Could not send the message: Something went wrong."))).toBe(true);
    expect(openWindowHandoff).toHaveBeenCalledWith(expect.objectContaining({
      draft: expect.objectContaining({ to: "x@y.z", subject: "Hi again" }),
    }));
  });
});

describe("a send waiting out its undo window", () => {
  afterEach(() => vi.useRealTimers());

  async function sendInline() {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    render(Reader);
    mail.startCompose("reply");
    await tick();
    await screen.findByRole("region", { name: "Reply" });
    const sendButton = await vi.waitFor(() => {
      const b = document.querySelector<HTMLButtonElement>(".cmdbar .cmd.primary");
      if (!b || b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    return { send };
  }

  it("is not cancelled when the reader goes away (folder switch, dropped row): it goes out and the pill stays", async () => {
    const { send } = await sendInline();
    mail.closeReader();
    await vi.advanceTimersByTimeAsync(1000);
    expect(screen.queryByRole("region", { name: "Reply" })).toBeNull();
    expect(toasts.items.some((t) => t.message === "Sending…")).toBe(true);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(5000);
    expect(send).toHaveBeenCalledTimes(1);
    expect(api.saveDraft).not.toHaveBeenCalled();
  });

  it("opening another message leaves the send alone", async () => {
    const { send } = await sendInline();
    mail.list.messages = [...mail.list.messages, live("a", "INBOX", 9, 1, { seen: true })];
    vi.spyOn(api, "getMessage").mockResolvedValue({ ...detail, uid: 9 } as never);
    await mail.open(rowKey(mail.list.messages[1]));
    expect(mail.reader.openKey).toBe(rowKey(mail.list.messages[1]));
    await vi.advanceTimersByTimeAsync(5500);
    expect(send).toHaveBeenCalledTimes(1);
  });
});

describe("Send with edits not yet saved", () => {
  afterEach(() => vi.useRealTimers());
  const ref = draftAt;

  const undoToast = () => toasts.items.find((t) => t.action?.label === "Undo");

  it("owns a send from Send until it has settled: busy throughout, and the send runs once the window ends", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const { dialog, sendButton } = await openModal();
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    sendButton.click();
    expect(isSendBusy()).toBe(true);
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS - 100);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(200);
    expect(send).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(0);
    expect(isSendBusy()).toBe(false);
  });

  it("a saved draft with an attachment: Send starts no save and sends the attachment by the draft's own UID", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const save = vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: ref(7), previousRemoved: true });
    const { dialog, sendButton } = await openModal({
      forward: { ref: ref(4), attachments: [{ index: 0, filename: "a.pdf", size: 10 }] },
      resume: { draft: ref(4), html: "<p>hi</p>", identityId: null, remoteImages: "none" },
    });
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(save).not.toHaveBeenCalled();
    expect(send).toHaveBeenCalledTimes(1);
    const [, , content, , saved] = send.mock.calls[0] as unknown as [unknown, unknown, { forward: { message: { uid: number }; indexes: number[] } }, unknown, unknown];
    expect(saved).toEqual(ref(4));
    expect(content.forward).toMatchObject({ message: { uid: 4 }, indexes: [0] });
  });

  it("a failed autosave does not block Send: the message goes out from memory", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(api, "saveDraft").mockRejectedValue(new Error("Drafts down"));
    const { dialog, sendButton } = await openModal();
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    await vi.advanceTimersByTimeAsync(4100);
    sendButton.click();
    expect(mail.composer.draft).toBeNull();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][4]).toBeNull();
  });

  it("a delivery failure after the composer is gone reopens it with the uncertain-delivery warning and retry confirmation", async () => {
    vi.spyOn(mail, "send").mockRejectedValue(new Error("boom"));
    const { view, sendButton } = await openModal();
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    view.unmount();
    await vi.advanceTimersByTimeAsync(5500);
    expect(openWindowHandoff).toHaveBeenCalledWith(expect.objectContaining({
      handoff: expect.objectContaining({ uncertain: true }),
    }));
    const reopened = openWindowHandoff.mock.calls.at(-1)![0];
    vi.useRealTimers();
    render(ComposerTestHost, { draft: reopened.draft, handoff: reopened.handoff });
    expect(await screen.findByText(/Delivery may have succeeded/)).toBeTruthy();
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    const retry = await vi.waitFor(() => {
      const b = within(dialog).getByRole("button", { name: "Send", hidden: true }) as HTMLButtonElement;
      if (b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    retry.click();
    expect(await screen.findByText("Send again?")).toBeTruthy();
  });

  it("Undo reopens a compose window from memory with the draft the last save returned, starting no IMAP call", async () => {
    vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const save = vi.spyOn(api, "saveDraft").mockResolvedValueOnce({ draft: ref(7), previousRemoved: true });
    const get = vi.spyOn(api, "getDraft").mockReturnValue(new Promise(() => {}));
    const { dialog, sendButton } = await openModal();
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    await vi.advanceTimersByTimeAsync(4100);
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again, again" } });
    sendButton.click();
    undoToast()!.action!.run();
    await vi.advanceTimersByTimeAsync(0);
    expect(openWindowHandoff).toHaveBeenCalledWith({
      draft: expect.objectContaining({ subject: "Hi again, again" }),
      handoff: expect.objectContaining({ saved: ref(7) }),
    });
    expect(get).not.toHaveBeenCalled();
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("Send refuses a draft that another send has claimed", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const save = vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: ref(7), previousRemoved: true });
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    render(ComposerTestHost, { draft: { ...emptyDraft("a"), to: "x@y.z", subject: "Hi", resume: { draft: ref(4), html: "<p>hi</p>", identityId: null, remoteImages: "none" } } });
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    const sendButton = await vi.waitFor(() => {
      const b = within(dialog).getByRole("button", { name: "Send", hidden: true }) as HTMLButtonElement;
      if (b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    const claim = claimSend(ref(4));
    sendButton.click();
    await tick();
    expect(await screen.findByText("This message is being sent.")).toBeTruthy();
    expect(save).not.toHaveBeenCalled();
    expect(send).not.toHaveBeenCalled();
    claim!.release();
  });

  it("a readback that failed after an earlier save keeps Send in the composer with its error: nothing is claimed or sent", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: ref(7), previousRemoved: true });
    vi.spyOn(api, "getDraft").mockRejectedValue(new Error("IMAP down"));
    const { dialog, sendButton, isClosed } = await openModal({
      forward: { ref: ref(4), attachments: [{ index: 0, filename: "a.pdf", size: 10 }] },
      resume: { draft: ref(4), html: "<p>hi</p>", identityId: null, remoteImages: "none" },
    });
    await fireEvent.input(subjectOf(dialog), { target: { value: "Hi again" } });
    await vi.advanceTimersByTimeAsync(4100);
    sendButton.click();
    await tick();
    expect(isClosed()).toBe(false);
    expect(within(dialog).getByRole("alert", { hidden: true }).textContent).toContain("Could not read the attachments back");
    expect(isSendPending(ref(7))).toBe(false);
    await vi.advanceTimersByTimeAsync(6000);
    expect(send).not.toHaveBeenCalled();
    expect(subjectOf(dialog).value).toBe("Hi again");
  });
});

describe("Open in window after a failed send", () => {
  afterEach(() => vi.useRealTimers());

  it("keeps the uncertain-delivery state in the handoff", async () => {
    vi.spyOn(mail, "send").mockRejectedValue(new Error("boom"));
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    const pop = vi.spyOn(mail, "popOutCompose").mockResolvedValue("compose-9");
    render(Reader);
    mail.startCompose("reply");
    await tick();
    await screen.findByRole("region", { name: "Reply" });
    const sendButton = await vi.waitFor(() => {
      const b = document.querySelector<HTMLButtonElement>(".cmdbar .cmd.primary");
      if (!b || b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(5600);
    expect(await screen.findByText(/Delivery may have succeeded/)).toBeTruthy();
    document.querySelector<HTMLButtonElement>('button[aria-label="More actions"]')!.click();
    await vi.advanceTimersByTimeAsync(0);
    const item = await screen.findByRole("menuitem", { name: "Open in window" });
    item.click();
    await vi.advanceTimersByTimeAsync(50);
    expect(pop).toHaveBeenCalledOnce();
    expect(pop.mock.calls[0][1]).toMatchObject({ uncertain: true });
    expect(mail.composer.draft).toBeNull();
  });
});

describe("composer Tab path and quoted original removal", () => {
  it("keeps the signature picker out of the Subject -> body tab path in the window composer", async () => {
    mail.prefs.signatures = [{ id: "s1", name: "Work", html: "<p>SIG</p>" }];
    render(ComposerTestHost, { draft: emptyDraft("a") });
    await tick();
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    await within(dialog).findByRole("textbox", { name: "Message body", hidden: true });
    const focusables = [...dialog.querySelectorAll<HTMLElement>("input:not([type=hidden]), button:not(:disabled), [role=textbox]")].filter((el) => el.tabIndex >= 0);
    const subjectIdx = focusables.indexOf(within(dialog).getByLabelText("Subject"));
    const bodyIdx = focusables.indexOf(within(dialog).getByRole("textbox", { name: "Message body", hidden: true }));
    expect(subjectIdx).toBeGreaterThanOrEqual(0);
    expect(bodyIdx).toBe(subjectIdx + 1);
  });

  it("shows Remove original in the window composer only when a quote exists, and clicking it removes data-mindy-quote", async () => {
    const view = render(ComposerTestHost, { draft: emptyDraft("a") });
    await tick();
    const dialogNew = await screen.findByRole("main", { name: "New message", hidden: true });
    await within(dialogNew).findByRole("textbox", { name: "Message body", hidden: true });
    expect(within(dialogNew).queryByRole("button", { name: "Remove original", hidden: true })).toBeNull();
    view.unmount();

    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    render(ComposerTestHost, { draft: { ...emptyDraft("a"), mode: "reply", to: "alan@example.org", quote: "<p>Old mail</p>" } });
    const dialogReply = await screen.findByRole("main", { name: "Reply", hidden: true });
    const removeBtn = await within(dialogReply).findByRole("button", { name: "Remove original", hidden: true });
    await userEvent.setup().click(removeBtn);
    await tick();
    expect(within(dialogReply).queryByRole("button", { name: "Remove original", hidden: true })).toBeNull();

    await userEvent.setup().click(within(dialogReply).getByRole("button", { name: "Send", hidden: true }));
    await vi.waitFor(() => expect(send).toHaveBeenCalled(), { timeout: 6500 });
    const sent = send.mock.calls[0][2] as { html: string };
    expect(sent.html).not.toContain("data-mindy-quote");
  }, 8000);

  it("inline composer Remove original hides the original section and omits data-mindy-quote while keeping forwarded attachments", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    const user = userEvent.setup();
    render(Reader);
    mail.startCompose("forward");
    await tick();
    const region = await screen.findByRole("region", { name: "Forward" });
    const orig = within(region).getByRole("region", { name: "Original message" });
    expect(within(region).getByText("plan.pdf")).toBeTruthy();

    await user.click(within(orig).getByRole("button", { name: "Remove original" }));
    await tick();
    expect(within(region).queryByRole("region", { name: "Original message" })).toBeNull();
    expect(within(region).getByText("plan.pdf")).toBeTruthy();

    await user.type(within(region).getByRole("combobox", { name: "To" }), "bo@example.com{Enter}");
    const sendBtn = await vi.waitFor(() => {
      const b = document.querySelector<HTMLButtonElement>(".cmdbar .cmd.primary");
      if (!b || b.disabled) throw new Error("not ready");
      return b;
    });
    await user.click(sendBtn);
    await vi.waitFor(() => expect(send).toHaveBeenCalled(), { timeout: 6500 });
    const sent = send.mock.calls[0][2] as { html: string; forward?: { indexes: number[] } };
    expect(sent.html).not.toContain("data-mindy-quote");
    expect(sent.forward?.indexes).toEqual([0]);
  }, 8000);

  it("inline composer Edit original reveals the quoted original in the editor and hides the read-only preview", async () => {
    const user = userEvent.setup();
    render(Reader);
    mail.startCompose("reply");
    await tick();
    const region = await screen.findByRole("region", { name: "Reply" });
    const orig = within(region).getByRole("region", { name: "Original message" });
    expect(region.querySelector(".editor.hideQuote")).not.toBeNull();

    await user.click(within(orig).getByRole("button", { name: "Edit original" }));
    await tick();
    expect(within(region).queryByRole("region", { name: "Original message" })).toBeNull();
    expect(region.querySelector(".editor.hideQuote")).toBeNull();
    expect(region.querySelector("[data-mindy-quote]")).not.toBeNull();
  });

  it("Insert image in window Composer uses api.pickInlineImage and overLimit counts inline image bytes", async () => {
    // 24 MB file attachment + ~2.1 MB decoded inline image (2.8M base64 chars) > 25 MB limit
    const inlineBase64 = "A".repeat(2_800_000);
    const pickInline = vi.spyOn(api, "pickInlineImage").mockResolvedValue({
      src: `data:image/png;base64,${inlineBase64}`,
      width: 800,
      height: 600,
      name: "large.png",
    });
    const draft = { ...emptyDraft("a"), forward: { ref: refOfRow(mail.list.messages[0]), attachments: [{ index: 0, filename: "big.bin", size: 24 * 1024 * 1024 }] } };
    render(ComposerTestHost, { draft });
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    const insertBtn = await within(dialog).findByRole("button", { name: "Insert image", hidden: true });
    await userEvent.setup().click(insertBtn);
    await vi.waitFor(() => expect(pickInline).toHaveBeenCalledOnce());

    await vi.waitFor(() => {
      expect(within(dialog).getByText(/the limit is 25 MB/)).toBeTruthy();
      expect((within(dialog).getByRole("button", { name: "Send", hidden: true }) as HTMLButtonElement).disabled).toBe(true);
    });
  }, 15_000);

  it("always shows the signature picker in window composer even with no signatures, and refreshes on window focus", async () => {
    mail.prefs.signatures = [];
    const loadSpy = vi.spyOn(mail, "loadSignatures").mockImplementation(async () => {
      mail.prefs.signatures = [{ id: "s2", name: "Personal", html: "<p>Me</p>" }];
      return true;
    });
    const user = userEvent.setup();
    render(ComposerTestHost, { draft: emptyDraft("a") });
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    await within(dialog).findByRole("textbox", { name: "Message body", hidden: true });

    const picker = within(dialog).getByRole("button", { name: /Signature/ });
    expect(picker.textContent).toContain("No signature");
    await user.click(picker);
    expect(await screen.findByRole("option", { name: "No signatures saved (Settings → Signatures and identities)" })).toBeTruthy();
    await user.keyboard("{Escape}");

    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => expect(loadSpy).toHaveBeenCalledOnce());
    await user.click(picker);
    expect(await screen.findByRole("option", { name: "Personal" })).toBeTruthy();
  });

  it("preserves raw HTML table signatures when composing, switching, and sending", async () => {
    vi.useFakeTimers();
    try {
      const tableHtml = '<table cellpadding="4" style="color: rgb(10, 20, 30)"><tbody><tr><td><strong>Ana</strong></td><td>CTO</td></tr></tbody></table>';
      mail.prefs.signatures = [
        { id: "ord", name: "Simple", html: "<p>ORD-SIG</p>" },
        { id: "raw", name: "Brand Table", html: tableHtml },
      ];
      mail.prefs.signatureDefaults = { a: "ord" };
      const sendSpy = vi.spyOn(mail, "send").mockResolvedValue(undefined);
      const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
      render(ComposerTestHost, { draft: { ...emptyDraft("a"), to: "bob@example.com", subject: "Hi" } });
      const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
      const textbox = await within(dialog).findByRole("textbox", { name: "Message body", hidden: true });
      expect(textbox.textContent).toContain("ORD-SIG");

      const picker = within(dialog).getByRole("button", { name: /Signature/ });
      await user.click(picker);
      await user.click(await screen.findByRole("option", { name: "Brand Table" }));
      expect(textbox.querySelector("table")).toBeTruthy();
      expect(textbox.querySelector('[data-mindy-signature="raw"]')?.getAttribute("contenteditable")).toBe("false");
      expect(textbox.textContent).not.toContain("ORD-SIG");

      await user.click(picker);
      await user.click(await screen.findByRole("option", { name: "No signature" }));
      expect(textbox.querySelector("table")).toBeNull();

      await user.click(picker);
      await user.click(await screen.findByRole("option", { name: "Brand Table" }));
      expect(textbox.querySelector("table")).toBeTruthy();

      await user.click(within(dialog).getByRole("button", { name: "Send", hidden: true }));
      await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
      expect(sendSpy).toHaveBeenCalledOnce();
      const content = sendSpy.mock.calls[0][2] as { html: string; text: string };
      expect(content.html).toContain("<table");
      expect(content.html).toContain('cellpadding="4"');
      expect(content.html).toContain("color: rgb(10, 20, 30)");
      expect(content.text).toContain("Ana CTO");
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps an ordinary signature block and text typed inside it when the active signature is deleted before window focus", async () => {
    mail.prefs.signatures = [{ id: "s1", name: "Work", html: "<p>SIG-ORD</p>" }];
    mail.prefs.signatureDefaults = { a: "s1" };
    const listSpy = vi.spyOn(api, "listSignatures").mockResolvedValue({ signatures: [], defaults: {}, replyDefaults: {} });
    render(ComposerTestHost, { draft: emptyDraft("a") });
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    const textbox = await within(dialog).findByRole("textbox", { name: "Message body", hidden: true });
    const sigEl = textbox.querySelector('[data-mindy-signature="s1"]')!;
    expect(sigEl.textContent).toContain("SIG-ORD");
    const sigP = sigEl.querySelector("p")!;
    sigP.textContent = "SIG-ORD edited by user";

    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => expect(listSpy).toHaveBeenCalledOnce());
    await vi.waitFor(() => expect(within(dialog).getByRole("button", { name: /Signature/ }).textContent).toContain("No signature"));
    expect(textbox.textContent).toContain("SIG-ORD edited by user");
    expect(textbox.querySelector('[data-mindy-signature]')).toBeTruthy();
  });

  it("removes a raw signature block when the active raw signature is deleted before window focus", async () => {
    mail.prefs.signatures = [{ id: "raw1", name: "Table", html: "<table><tr><td>RAW-DELETED</td></tr></table>" }];
    mail.prefs.signatureDefaults = { a: "raw1" };
    const listSpy = vi.spyOn(api, "listSignatures").mockResolvedValue({ signatures: [], defaults: {}, replyDefaults: {} });
    render(ComposerTestHost, { draft: emptyDraft("a") });
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    const textbox = await within(dialog).findByRole("textbox", { name: "Message body", hidden: true });
    expect(textbox.textContent).toContain("RAW-DELETED");

    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => expect(listSpy).toHaveBeenCalledOnce());
    await vi.waitFor(() => expect(textbox.textContent).not.toContain("RAW-DELETED"));
    expect(textbox.querySelector('[data-mindy-signature="raw1"]')).toBeNull();
  });

  it("keeps a raw signature block when api.listSignatures rejects on window focus", async () => {
    mail.prefs.signatures = [{ id: "raw1", name: "Table", html: "<table><tr><td>RAW-KEEP</td></tr></table>" }];
    mail.prefs.signatureDefaults = { a: "raw1" };
    const listSpy = vi.spyOn(api, "listSignatures").mockRejectedValue(new Error("offline"));
    render(ComposerTestHost, { draft: emptyDraft("a") });
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    const textbox = await within(dialog).findByRole("textbox", { name: "Message body", hidden: true });
    expect(textbox.textContent).toContain("RAW-KEEP");

    mail.prefs.signatures = [];
    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => expect(listSpy).toHaveBeenCalledOnce());
    await tick();
    expect(textbox.textContent).toContain("RAW-KEEP");
    expect(textbox.querySelector('[data-mindy-signature="raw1"]')).toBeTruthy();
  });

  it("removes a raw signature block from a resumed draft on window focus when the signature was deleted", async () => {
    mail.prefs.signatures = [{ id: "raw1", name: "Table", html: "<table><tr><td>RAW-DRAFT</td></tr></table>" }];
    const listSpy = vi.spyOn(api, "listSignatures").mockResolvedValue({ signatures: [], defaults: {}, replyDefaults: {} });
    render(ComposerTestHost, {
      draft: {
        ...emptyDraft("a"),
        resume: {
          draft: { accountId: "a", folder: "Drafts", uid: 4, uidValidity: 1 },
          html: '<p>Hi</p><div data-mindy-signature="raw1"><table><tr><td>RAW-DRAFT</td></tr></table></div>',
          identityId: null,
          remoteImages: "none",
        },
      },
    });
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    const textbox = await within(dialog).findByRole("textbox", { name: "Message body", hidden: true });
    expect(textbox.textContent).toContain("RAW-DRAFT");
    expect(textbox.querySelector('[data-mindy-signature="raw1"]')).toBeTruthy();

    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => expect(listSpy).toHaveBeenCalledOnce());
    await vi.waitFor(() => expect(textbox.textContent).not.toContain("RAW-DRAFT"));
    expect(textbox.querySelector('[data-mindy-signature="raw1"]')).toBeNull();
  });

  it("updates node view and sends plain markup when an open raw signature is edited down to plain HTML in Settings", async () => {
    mail.prefs.signatures = [{ id: "raw1", name: "Table", html: "<table><tr><td>RAW-TABLE</td></tr></table>" }];
    mail.prefs.signatureDefaults = { a: "raw1" };
    const listSpy = vi.spyOn(api, "listSignatures").mockResolvedValue({
      signatures: [{ id: "raw1", name: "Table", html: "<p>Plain updated</p>" }],
      defaults: { a: "raw1" },
      replyDefaults: {},
    });
    const sendSpy = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);

    render(ComposerTestHost, { draft: { ...emptyDraft("a"), to: "x@y.z", subject: "Hi" } });
    const dialog = await screen.findByRole("main", { name: "New message", hidden: true });
    const textbox = await within(dialog).findByRole("textbox", { name: "Message body", hidden: true });
    expect(textbox.textContent).toContain("RAW-TABLE");

    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => expect(listSpy).toHaveBeenCalledOnce());
    await vi.waitFor(() => expect(textbox.textContent).toContain("Plain updated"));
    expect(textbox.textContent).not.toContain("RAW-TABLE");

    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    try {
      const sendBtn = within(dialog).getByRole("button", { name: "Send", hidden: true }) as HTMLButtonElement;
      sendBtn.click();
      await vi.advanceTimersByTimeAsync(UNDO_SEND_MS + 100);
      await vi.waitFor(() => expect(sendSpy).toHaveBeenCalledOnce());
      const content = sendSpy.mock.calls[0][2] as { html: string; text: string };
      expect(content.html).toContain('<div data-mindy-signature="raw1"><p>Plain updated</p></div>');
    } finally {
      vi.useRealTimers();
    }
  });

  it("loads quoted original remote images on Show images while keeping un-embedded signature images as placeholders", async () => {
    mail.prefs.signatures = [{ id: "ord1", name: "Ord", html: '<p>Ana <img src="https://sig.example/beacon.png"></p>' }];
    const draftRef = { accountId: "a", folder: "Drafts", uid: 9, uidValidity: 1 };
    const getDraftSpy = vi.spyOn(api, "getDraft").mockResolvedValue({
      message: {
        html: '<p>Reply</p><div data-mindy-signature="ord1"><p>Ana <img src="https://sig.example/beacon.png"></p></div><div data-mindy-quote><p>Orig <img src="https://quote.example/pic.png"></p></div>',
      },
    } as never);

    render(ComposerTestHost, {
      draft: {
        ...emptyDraft("a"),
        mode: "reply",
        resume: {
          draft: draftRef,
          html: '<p>Reply</p><div data-mindy-signature="ord1"><p>Ana <img src="https://sig.example/beacon.png"></p></div><div data-mindy-quote><p>Orig</p></div>',
          identityId: null,
          remoteImages: "blocked",
        },
      },
    });

    const dialog = await screen.findByRole("main", { name: "Reply", hidden: true });
    const textbox = await within(dialog).findByRole("textbox", { name: "Message body", hidden: true });
    expect(textbox.querySelector('img[src="https://sig.example/beacon.png"]')).toBeNull();
    expect(within(dialog).getByRole("img", { name: "Image not saved in the signature", hidden: true })).toBeTruthy();

    const showBtn = await vi.waitFor(() => {
      const b = within(dialog).getByRole("button", { name: "Show images", hidden: true }) as HTMLButtonElement;
      if (b.disabled) throw new Error("not ready");
      return b;
    });
    showBtn.click();
    await vi.waitFor(() => expect(getDraftSpy).toHaveBeenCalledOnce());
    await vi.waitFor(() => {
      expect(textbox.querySelector('[data-mindy-quote] img[src="https://quote.example/pic.png"]')).not.toBeNull();
    });
    expect(textbox.querySelector('[data-mindy-signature="ord1"] img')).toBeNull();
    expect(within(dialog).getByRole("img", { name: "Image not saved in the signature", hidden: true })).toBeTruthy();
  });
});
