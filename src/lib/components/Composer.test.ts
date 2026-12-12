// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { takeHandoff } from "#lib/compose-handoff";
import { emptyDraft } from "#lib/format";
import { claimSend, isSendPending } from "#lib/pending-registry";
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
    mail.accounts.items = [account, second];
    render(Composer, { draft: emptyDraft("a") });
    await tick();
    expect(screen.getByText("From")).toBeTruthy();
  });

  it("starts from the default signature of its mode (new vs reply)", async () => {
    mail.prefs.signatures = [{ id: "n", name: "New sig", html: "<p>SIG-NEW</p>" }, { id: "r", name: "Reply sig", html: "<p>SIG-REPLY</p>" }];
    mail.prefs.signatureDefaults = { a: "n" };
    mail.prefs.signatureReplyDefaults = { a: "r" };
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
    expect(mail.composer.inline).toBe(false);
    expect(mail.composer.draft?.inReplyTo).toBe("<m@x>");
  });

  it("Escape closes an untouched inline reply", async () => {
    const { user, region } = await reply();
    await user.click(within(region).getByRole("textbox", { name: "Subject" }));
    await user.keyboard("{Escape}");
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
    mail.list.messages = [...mail.list.messages, live("a", "INBOX", 9, 1, { seen: true })];
    vi.spyOn(api, "getMessage").mockResolvedValue({ ...detail, uid: 9 } as never);
    await mail.open(rowKey(mail.list.messages[1]));
    expect(mail.reader.openKey).toBe(rowKey(mail.list.messages[1]));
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

  const undoToast = () => toasts.items.find((t) => t.action?.label === "Undo");
  const sending = () => toasts.items.some((t) => /Sending in \d s/.test(t.message));

  it("saves them once before the snapshot, shows 'Saving draft…', and sends from the new draft", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    let finish!: () => void;
    const save = vi.spyOn(api, "saveDraft").mockImplementation(() => new Promise((resolve) => { finish = () => resolve({ draft: ref(7), previousRemoved: true }); }));
    const del = vi.spyOn(api, "deleteDraft").mockResolvedValue(true);
    const { dialog, sendButton } = await openModal();
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    expect(save).toHaveBeenCalledTimes(1);
    expect((save.mock.calls[0][0] as { subject: string }).subject).toBe("Hi again");
    expect(sendButton.textContent).toContain("Saving draft…");
    expect(sending()).toBe(false);
    await vi.advanceTimersByTimeAsync(10000); // the wait is not raced against a client timeout
    expect(send).not.toHaveBeenCalled();
    finish();
    await vi.advanceTimersByTimeAsync(0);
    expect(sending()).toBe(true);
    await vi.advanceTimersByTimeAsync(5500);
    expect(save).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][4]).toEqual(ref(7));
    expect(del).not.toHaveBeenCalled();
  });

  it("owns a send from the start of preparation until normal delivery settles", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    let finish!: () => void;
    vi.spyOn(api, "saveDraft").mockImplementation(() => new Promise((resolve) => { finish = () => resolve({ draft: ref(7), previousRemoved: true }); }));
    const { dialog, sendButton } = await openModal();
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    sendButton.click();
    const { isSendBusy } = await import("#lib/pending-send");
    expect(isSendBusy()).toBe(true);
    await vi.advanceTimersByTimeAsync(100);
    expect(send).not.toHaveBeenCalled();
    finish();
    await vi.advanceTimersByTimeAsync(0);
    expect(isSendBusy()).toBe(true);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(5500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(isSendBusy()).toBe(false);
  });

  it("a saved draft with an attachment: the send uses the new draft's attachment source, never the removed UID", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const save = vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: ref(7), previousRemoved: true });
    const get = vi.spyOn(api, "getDraft").mockResolvedValue({
      message: { ...ref(7), subject: "Hi again", to: [], cc: [], references: [], html: "", remoteImages: "none", attachments: [{ index: 0, filename: "a.pdf", contentType: "application/pdf", size: 10 }] },
      bcc: [], inReplyTo: null, identityId: null, draft: ref(7),
    } as never);
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    render(Composer, { draft: {
      ...emptyDraft("a"), to: "x@y.z", subject: "Hi",
      forward: { ref: ref(4), attachments: [{ index: 0, filename: "a.pdf", size: 10 }] },
      resume: { draft: ref(4), html: "<p>hi</p>", identityId: null, remoteImages: "none" },
    } });
    const dialog = await screen.findByRole("dialog", { name: "New message", hidden: true });
    const sendButton = await vi.waitFor(() => {
      const b = within(dialog).getByRole("button", { name: "Send", hidden: true }) as HTMLButtonElement;
      if (b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(5500);
    expect(save).toHaveBeenCalledTimes(1);
    expect(save.mock.calls[0][1]).toEqual(ref(4));
    expect(send).toHaveBeenCalledTimes(1);
    const [, , content, , saved] = send.mock.calls[0] as unknown as [unknown, unknown, { forward: { message: { uid: number }; indexes: number[] } }, unknown, unknown];
    expect(saved).toEqual(ref(7));
    expect(content.forward).toMatchObject({ message: { uid: 7 }, indexes: [0] });
    expect(JSON.stringify(send.mock.calls[0])).not.toContain('"uid":4');
    expect(get.mock.calls.every(([r]) => (r as { uid: number }).uid === 7)).toBe(true);
  });

  it("a failed pre-snapshot save does not block: the undo window starts and the message goes out from memory", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(api, "saveDraft").mockRejectedValue(new Error("Drafts down"));
    const { dialog, sendButton } = await openModal();
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    expect(sending()).toBe(true);
    await vi.advanceTimersByTimeAsync(5500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][4]).toBeNull();
  });

  it("after the snapshot a hanging saveDraft/getDraft cannot delay the send", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const save = vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: ref(7), previousRemoved: true });
    const { dialog, sendButton } = await openModal();
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    save.mockReturnValue(new Promise(() => {}));
    vi.spyOn(api, "getDraft").mockReturnValue(new Promise(() => {}));
    await vi.advanceTimersByTimeAsync(5500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("an unmount while the pre-snapshot save is in flight still snapshots, claims and sends", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    let finish!: () => void;
    vi.spyOn(api, "saveDraft").mockImplementation(() => new Promise((resolve) => { finish = () => resolve({ draft: ref(8), previousRemoved: false }); }));
    const { view, dialog, sendButton } = await openModal();
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    await vi.advanceTimersByTimeAsync(4100); // the autosave starts and hangs
    sendButton.click();
    view.unmount();
    await vi.advanceTimersByTimeAsync(100);
    expect(sending()).toBe(false);
    finish();
    await vi.advanceTimersByTimeAsync(0);
    expect(sending()).toBe(true);
    await mail.resumeDraft(ref(8));
    expect(toasts.items.some((t) => t.message === "This message is being sent.")).toBe(true);
    await vi.advanceTimersByTimeAsync(5500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send.mock.calls[0][4]).toEqual(ref(8));
  });

  it("Undo after the composer is gone reopens the message from memory without any awaited IMAP call", async () => {
    vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: ref(7), previousRemoved: true });
    const { view, dialog, sendButton } = await openModal();
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    view.unmount();
    mail.composer.reset();
    const get = vi.spyOn(api, "getDraft").mockReturnValue(new Promise(() => {}));
    const save = vi.spyOn(api, "saveDraft").mockReturnValue(new Promise(() => {}));
    save.mockClear();
    undoToast()!.action!.run();
    await vi.advanceTimersByTimeAsync(0);
    expect(mail.composer.draft).toMatchObject({ subject: "Hi again" });
    expect(takeHandoff()).toMatchObject({ saved: ref(7) });
    expect(get).not.toHaveBeenCalled();
    expect(save).not.toHaveBeenCalled();
  });

  it("a delivery failure after the composer is gone reopens it with the uncertain-delivery warning and retry confirmation", async () => {
    vi.spyOn(mail, "send").mockRejectedValue(new Error("boom"));
    const { view, sendButton } = await openModal();
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    view.unmount();
    mail.composer.reset();
    await vi.advanceTimersByTimeAsync(5500);
    expect(mail.composer.draft).not.toBeNull();
    vi.useRealTimers();
    render(Composer, { draft: mail.composer.draft! });
    expect(await screen.findByText(/Delivery may have succeeded/)).toBeTruthy();
    const dialog = await screen.findByRole("dialog", { name: "New message", hidden: true });
    const retry = await vi.waitFor(() => {
      const b = within(dialog).getByRole("button", { name: "Send", hidden: true }) as HTMLButtonElement;
      if (b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    retry.click();
    expect(await screen.findByText("Send again?")).toBeTruthy();
  });

  it("Send refuses a draft that another send has claimed", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    const save = vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: ref(7), previousRemoved: true });
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    render(Composer, { draft: { ...emptyDraft("a"), to: "x@y.z", subject: "Hi", resume: { draft: ref(4), html: "<p>hi</p>", identityId: null, remoteImages: "none" } } });
    const dialog = await screen.findByRole("dialog", { name: "New message", hidden: true });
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

  it("Send refuses when the draft is claimed during the pre-send save (atomic claim), without sending", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    let other: ReturnType<typeof claimSend> = null;
    vi.spyOn(api, "saveDraft").mockImplementation(async () => {
      other = claimSend(ref(7));
      return { draft: ref(7), previousRemoved: true };
    });
    const { dialog, sendButton } = await openModal();
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    expect(toasts.items.some((t) => t.message === "This message is being sent.")).toBe(true);
    expect(undoToast()).toBeUndefined();
    await vi.advanceTimersByTimeAsync(6000);
    expect(send).not.toHaveBeenCalled();
    expect(sendButton.disabled).toBe(false);
    other!.release();
  });

  it("a failed attachment readback after the pre-send save aborts Send: error toast, composer editable, nothing claimed or sent", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: ref(7), previousRemoved: true });
    vi.spyOn(api, "getDraft").mockRejectedValue(new Error("IMAP down"));
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    render(Composer, { draft: {
      ...emptyDraft("a"), to: "x@y.z", subject: "Hi",
      forward: { ref: ref(4), attachments: [{ index: 0, filename: "a.pdf", size: 10 }] },
      resume: { draft: ref(4), html: "<p>hi</p>", identityId: null, remoteImages: "none" },
    } });
    const dialog = await screen.findByRole("dialog", { name: "New message", hidden: true });
    const sendButton = await vi.waitFor(() => {
      const b = within(dialog).getByRole("button", { name: "Send", hidden: true }) as HTMLButtonElement;
      if (b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    await fireEvent.input(within(dialog).getByLabelText("Subject"), { target: { value: "Hi again" } });
    sendButton.click();
    await vi.advanceTimersByTimeAsync(100);
    expect(toasts.items.some((t) => t.kind === "error" && /Could not read the attachments back/.test(t.message))).toBe(true);
    expect(undoToast()).toBeUndefined();
    expect(isSendPending(ref(7))).toBe(false);
    await vi.advanceTimersByTimeAsync(6000);
    expect(send).not.toHaveBeenCalled();
    expect(sendButton.disabled).toBe(false);
    expect((within(dialog).getByLabelText("Subject") as HTMLInputElement).value).toBe("Hi again");
  });
});

describe("Open in window after a failed send", () => {
  afterEach(() => vi.useRealTimers());

  it("keeps the uncertain-delivery state in the handoff", async () => {
    vi.spyOn(mail, "send").mockRejectedValue(new Error("boom"));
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
    await vi.advanceTimersByTimeAsync(5600);
    expect(await screen.findByText(/Delivery may have succeeded/)).toBeTruthy();
    document.querySelector<HTMLButtonElement>('button[aria-label="More actions"]')!.click();
    await vi.advanceTimersByTimeAsync(0);
    const item = await screen.findByRole("menuitem", { name: "Open in window" });
    item.click();
    await vi.advanceTimersByTimeAsync(50);
    expect(mail.composer.inline).toBe(false);
    expect(takeHandoff()).toMatchObject({ uncertain: true });
  });
});
