// @vitest-environment happy-dom
import { cleanup, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { SIGNATURE_MAX_HTML_BYTES } from "#lib/signatures";
import { mail } from "#lib/store.svelte";
import type { SavedSignature } from "#lib/types";
import SignaturesSettings from "./SignaturesSettings.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

const IMAGE = { src: "data:image/png;base64,AAAA", width: 120, height: 40, name: "logo.png" };
const sig = { id: "s1", name: "Work", html: "<p>Ana</p>" };

beforeEach(() => {
  vi.restoreAllMocks();
  mail.accounts.items = [];
  mail.prefs.signatures = [sig];
  mail.prefs.pendingSignatureDeletes = [];
  vi.spyOn(mail, "ensureSignatures").mockResolvedValue(undefined as never);
});
afterEach(cleanup);

describe("signatures settings: optimize", () => {
  it("shows the optimize action and, after it ran, the summary with its failures", async () => {
    vi.spyOn(mail, "optimizeSignatures").mockResolvedValue({ updated: 1, embedded: 2, optimized: 1, failed: [{ signature: "Work", url: "https://x.example/a.png", kind: "timeout" }] });
    render(SignaturesSettings);
    await userEvent.setup().click(screen.getByRole("button", { name: /Optimize signatures/ }));
    const summary = await screen.findByText("2 images embedded, 1 optimized, 1 failed.");
    expect(summary.closest("[role=status]")?.textContent).toContain("Work — https://x.example/a.png: The image took too long to download.");
  });

  it("is disabled while there is nothing to optimize", () => {
    mail.prefs.signatures = [];
    render(SignaturesSettings);
    expect((screen.getByRole("button", { name: /Optimize signatures/ }) as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("signature sheet", () => {
  async function openSheet() {
    const user = userEvent.setup();
    render(SignaturesSettings);
    await user.click(screen.getByRole("button", { name: "Work" }));
    const dialog = await screen.findByRole("dialog", { name: "Edit signature", hidden: true });
    return { user, dialog };
  }

  it("its editor inserts the image from the native picker, and Done saves it", async () => {
    const pick = vi.spyOn(api, "pickSignatureImage").mockResolvedValue(IMAGE);
    const save = vi.spyOn(api, "saveSignature").mockImplementation(async (s) => ({ ...s }) as SavedSignature);
    const { user, dialog } = await openSheet();
    await user.click(within(dialog).getByRole("button", { name: "Insert image", hidden: true }));
    await vi.waitFor(() => expect(pick).toHaveBeenCalledOnce());
    await user.click(within(dialog).getByRole("button", { name: "Done", hidden: true }));
    await vi.waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][0].html).toContain(`src="${IMAGE.src}"`);
    expect(save.mock.calls[0][1]).toEqual([]);
    await vi.waitFor(() => expect(screen.queryByRole("dialog", { hidden: true })).toBeNull());
  });

  it("adopts the saved result and does not try again an image that already failed", async () => {
    vi.spyOn(api, "pickSignatureImage").mockResolvedValue(IMAGE);
    const remote = "https://cdn.example/logo.png";
    const save = vi.spyOn(api, "saveSignature")
      .mockResolvedValueOnce({ ...sig, html: `<p>Ana</p><img src="${remote}">`, imageFailures: [{ url: remote, kind: "unreadable" }], replacements: [] })
      .mockImplementation(async (s) => ({ ...s }) as SavedSignature);
    const { user, dialog } = await openSheet();
    await user.click(within(dialog).getByRole("button", { name: "Insert image", hidden: true }));
    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(1), { timeout: 4000 });
    expect((await within(dialog).findByText(`${remote}: The image can't be read.`, {}, { timeout: 2000 })).closest("[role=status]")?.textContent).toContain("Some images could not be embedded");
    // A further edit saves again, now telling the backend to skip the image that failed.
    await user.type(within(dialog).getByRole("textbox", { name: "Name", hidden: true }), "!");
    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(2), { timeout: 4000 });
    expect(save.mock.calls[1][1]).toEqual([remote]);
    await tick();
  });

  it("opens the editor when clicking anywhere on a signature card (including preview) while keeping the menu button separate", async () => {
    const user = userEvent.setup();
    const { container } = render(SignaturesSettings);
    const preview = container.querySelector(".preview") as HTMLElement;
    expect(getComputedStyle(preview).pointerEvents).not.toBe("none");
    await user.click(preview);
    expect(await screen.findByRole("dialog", { name: "Edit signature", hidden: true })).toBeTruthy();
  });

  it("shows inline undo feedback inside Settings when a signature is deleted and restores it on Undo", async () => {
    const user = userEvent.setup();
    const { container } = render(SignaturesSettings);
    await user.click(screen.getByRole("button", { name: "Actions for Work" }));
    await user.click(await screen.findByRole("menuitem", { name: "Delete" }));
    expect(screen.queryByRole("button", { name: "Work" })).toBeNull();
    const undoRow = await within(container).findByRole("status");
    expect(undoRow.textContent).toContain("Deleted “Work”");
    await user.click(within(undoRow).getByRole("button", { name: "Undo" }));
    expect(await screen.findByRole("button", { name: "Work" })).toBeTruthy();
  });

  it("blocks closing on Done when name is empty, shows need-name warning, and focuses the name input", async () => {
    const user = userEvent.setup();
    render(SignaturesSettings);
    await user.click(screen.getByRole("button", { name: /New signature/ }));
    const dialog = await screen.findByRole("dialog", { name: "New signature", hidden: true });
    await user.click(within(dialog).getByRole("button", { name: "Done", hidden: true }));
    expect(screen.getByRole("dialog", { name: "New signature", hidden: true })).toBeTruthy();
    expect(within(dialog).getByRole("alert").textContent).toContain("Add a name to save");
    expect(document.activeElement).toBe(within(dialog).getByRole("textbox", { name: "Name", hidden: true }));
  });

  it("renders table HTML in card preview, opens it in HTML mode without TipTap flattening, and saves raw HTML", async () => {
    const tableHtml = '<table cellpadding="0" style="color:red"><tbody><tr><td>Ana</td></tr></tbody></table>';
    mail.prefs.signatures = [{ id: "s1", name: "TableSig", html: tableHtml }];
    const save = vi.spyOn(api, "saveSignature").mockImplementation(async (s) => ({ ...s }) as SavedSignature);
    const user = userEvent.setup();
    const { container } = render(SignaturesSettings);
    expect(container.querySelector(".preview table")).not.toBeNull();
    expect(container.querySelector(".preview")?.textContent).not.toContain("<table");

    await user.click(screen.getByRole("button", { name: "TableSig" }));
    const dialog = await screen.findByRole("dialog", { name: "Edit signature", hidden: true });
    const htmlBox = within(dialog).getByRole("textbox", { name: "HTML", hidden: true }) as HTMLTextAreaElement;
    expect(htmlBox.value).toBe(tableHtml);
    await user.click(within(dialog).getByRole("button", { name: "Done", hidden: true }));
    await vi.waitFor(() => expect(screen.queryByRole("dialog", { hidden: true })).toBeNull());
    expect(save).not.toHaveBeenCalled();

    // Editing in HTML mode saves the raw table HTML directly.
    await user.click(screen.getByRole("button", { name: "TableSig" }));
    const dialog2 = await screen.findByRole("dialog", { name: "Edit signature", hidden: true });
    const htmlBox2 = within(dialog2).getByRole("textbox", { name: "HTML", hidden: true }) as HTMLTextAreaElement;
    await user.clear(htmlBox2);
    await user.type(htmlBox2, "<table><tr><td>Bob</td></tr></table>");
    await user.click(within(dialog2).getByRole("button", { name: "Done", hidden: true }));
    await vi.waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(save.mock.calls[0][0].html).toBe("<table><tr><td>Bob</td></tr></table>");
  });

  it("detects plain-text HTML markup pasted in Visual mode and switches to HTML mode with that content", async () => {
    const user = userEvent.setup();
    render(SignaturesSettings);
    await user.click(screen.getByRole("button", { name: /New signature/ }));
    const dialog = await screen.findByRole("dialog", { name: "New signature", hidden: true });
    const visualBox = within(dialog).getByRole("textbox", { name: "Signature", hidden: true });
    const pasted = '<table style="border:0"><tr><td>Bob</td></tr></table>';
    const dt = new DataTransfer();
    dt.setData("text/plain", pasted);
    visualBox.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
    const htmlBox = (await within(dialog).findByRole("textbox", { name: "HTML", hidden: true })) as HTMLTextAreaElement;
    expect(htmlBox.value).toBe(pasted);
  });

  it("disables Visual mode for a table signature and for HTML with a remote image, and enables it for plain formatted HTML", async () => {
    const user = userEvent.setup();
    mail.prefs.signatures = [
      { id: "tbl", name: "TableSig", html: "<table><tr><td>Ana</td></tr></table>" },
      { id: "rem", name: "RemoteImgSig", html: '<p>Hi <img src="https://evil.example/a.png"></p>' },
      { id: "plain", name: "PlainSig", html: "<p><strong>Ana</strong></p>" },
    ];
    render(SignaturesSettings);

    await user.click(screen.getByRole("button", { name: "TableSig" }));
    let dialog = await screen.findByRole("dialog", { name: "Edit signature", hidden: true });
    expect((within(dialog).getByRole("button", { name: "Visual", hidden: true }) as HTMLButtonElement).disabled).toBe(true);
    const modeSwitch = within(dialog).getByRole("group", { name: "Editor mode", hidden: true });
    const describedBy = modeSwitch.getAttribute("aria-describedby");
    expect(describedBy).toBeTruthy();
    expect(dialog.querySelector(`#${CSS.escape(describedBy!)}`)?.textContent).toContain("edited as HTML");
    await user.click(within(dialog).getByRole("button", { name: "Done", hidden: true }));
    await vi.waitFor(() => expect(screen.queryByRole("dialog", { hidden: true })).toBeNull());

    await user.click(screen.getByRole("button", { name: "RemoteImgSig" }));
    dialog = await screen.findByRole("dialog", { name: "Edit signature", hidden: true });
    expect((within(dialog).getByRole("button", { name: "Visual", hidden: true }) as HTMLButtonElement).disabled).toBe(true);
    await user.click(within(dialog).getByRole("button", { name: "Done", hidden: true }));
    await vi.waitFor(() => expect(screen.queryByRole("dialog", { hidden: true })).toBeNull());

    await user.click(screen.getByRole("button", { name: "PlainSig" }));
    dialog = await screen.findByRole("dialog", { name: "Edit signature", hidden: true });
    expect((within(dialog).getByRole("button", { name: "Visual", hidden: true }) as HTMLButtonElement).disabled).toBe(false);
    expect(within(dialog).getByRole("group", { name: "Editor mode", hidden: true }).getAttribute("aria-describedby")).toBeNull();
  });

  it("renders card preview as an inert non-button without nested links and still opens the editor on card click", async () => {
    const user = userEvent.setup();
    mail.prefs.signatures = [
      { id: "link1", name: "Acme", html: '<p><a href="https://acme.example">Acme</a></p>' },
    ];
    render(SignaturesSettings);

    const card = screen.getByRole("list", { name: "Saved signatures" }).querySelector("li.sig") as HTMLElement;
    expect(card.querySelector("button a[href]")).toBeNull();
    const link = card.querySelector('a[href="https://acme.example"]') as HTMLElement;
    expect(link).toBeTruthy();
    const preview = link.closest(".preview") as HTMLElement;
    expect(preview).toBeTruthy();
    expect(preview.tagName).not.toBe("BUTTON");
    expect(preview.hasAttribute("inert")).toBe(true);
    expect(link.closest("[aria-hidden='true']")).toBeNull();

    await user.click(preview);
    expect(await screen.findByRole("dialog", { name: "Edit signature", hidden: true })).toBeTruthy();
  });

  it("never mounts a remote img on HTML paste in Visual mode, shows pending placeholder, adopts data URI, and shows failed placeholder on imageFailures", async () => {
    const remote = "https://cdn.example/paste.png";
    const remoteFail = "https://cdn.example/fail.png";
    const save = vi.spyOn(api, "saveSignature")
      .mockResolvedValueOnce({
        id: "s1",
        name: "Work",
        html: `<p>Ana</p><p><img src="${IMAGE.src}"></p>`,
        replacements: [{ src: remote, replacement: IMAGE.src }],
        imageFailures: [],
      })
      .mockResolvedValueOnce({
        id: "s1",
        name: "Work",
        html: `<p>Ana</p><p><img src="${remoteFail}"></p>`,
        replacements: [],
        imageFailures: [{ url: remoteFail, kind: "unreadable" }],
      });

    const { dialog } = await openSheet();
    const visualBox = within(dialog).getByRole("textbox", { name: "Signature", hidden: true });
    const dt = new DataTransfer();
    dt.setData("text/html", `<p>Hi <img src="${remote}"></p>`);
    visualBox.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));

    await tick();
    expect(visualBox.querySelector(`img[src="${remote}"]`)).toBeNull();
    expect(within(dialog).getByRole("img", { name: "Saving image…", hidden: true })).toBeTruthy();

    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(1), { timeout: 4000 });
    expect(save.mock.calls[0][0].html).toContain(remote);

    await vi.waitFor(() => {
      const img = visualBox.querySelector<HTMLImageElement>(`img[src="${IMAGE.src}"]`);
      expect(img, visualBox.innerHTML).not.toBeNull();
    });

    // Now paste a failing remote image and verify the failed placeholder state.
    const dt2 = new DataTransfer();
    dt2.setData("text/html", `<p>Fail <img src="${remoteFail}"></p>`);
    visualBox.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt2, bubbles: true, cancelable: true }));
    await tick();
    expect(visualBox.querySelector(`img[src="${remoteFail}"]`)).toBeNull();
    expect(within(dialog).getByRole("img", { name: "Saving image…", hidden: true })).toBeTruthy();

    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(2), { timeout: 4000 });
    await vi.waitFor(() => {
      expect(within(dialog).getByRole("img", { name: "Image could not be saved", hidden: true })).toBeTruthy();
    });
    expect(within(dialog).getByText(`${remoteFail}: The image can't be read.`)).toBeTruthy();
  });

  it("never mounts a remote img when typing Markdown image syntax in Visual mode", async () => {
    const user = userEvent.setup();
    const { dialog } = await openSheet();
    const visualBox = within(dialog).getByRole("textbox", { name: "Signature", hidden: true });
    await user.click(visualBox);
    await user.type(visualBox, "![[logo](https://evil.example/md.png) ");
    await tick();
    expect(visualBox.querySelector('img[src="https://evil.example/md.png"]')).toBeNull();
    expect(within(dialog).getByRole("img", { name: "Saving image…", hidden: true })).toBeTruthy();
  });

  it("inserts a local image at the HTML textarea cursor and triggers autosave", async () => {
    const tableHtml = "<table><tr><td>Ana</td></tr></table>";
    mail.prefs.signatures = [{ id: "s1", name: "TableSig", html: tableHtml }];
    const pick = vi.spyOn(api, "pickSignatureImage").mockResolvedValue(IMAGE);
    const save = vi.spyOn(api, "saveSignature").mockImplementation(async (s) => ({ ...s }) as SavedSignature);
    const user = userEvent.setup();
    render(SignaturesSettings);
    await user.click(screen.getByRole("button", { name: "TableSig" }));
    const dialog = await screen.findByRole("dialog", { name: "Edit signature", hidden: true });
    const htmlBox = within(dialog).getByRole("textbox", { name: "HTML", hidden: true }) as HTMLTextAreaElement;
    const pos = tableHtml.indexOf("</td>");
    htmlBox.setSelectionRange(pos, pos);

    await user.click(within(dialog).getByRole("button", { name: "Insert image from file", hidden: true }));
    await vi.waitFor(() => expect(pick).toHaveBeenCalledOnce());
    expect(htmlBox.value).toBe(`<table><tr><td>Ana<img src="${IMAGE.src}" alt="logo.png" width="120" height="40"></td></tr></table>`);

    await vi.waitFor(() => expect(save).toHaveBeenCalledOnce(), { timeout: 4000 });
    expect(save.mock.calls[0][0].html).toBe(htmlBox.value);
  });

  it("refuses an oversized image in HTML mode with the budget error", async () => {
    const tableHtml = "<table><tr><td>Ana</td></tr></table>";
    mail.prefs.signatures = [{ id: "s1", name: "TableSig", html: tableHtml }];
    const huge = { ...IMAGE, src: "data:image/png;base64," + "A".repeat(SIGNATURE_MAX_HTML_BYTES) };
    vi.spyOn(api, "pickSignatureImage").mockResolvedValue(huge);
    const save = vi.spyOn(api, "saveSignature").mockImplementation(async (s) => ({ ...s }) as SavedSignature);
    const user = userEvent.setup();
    render(SignaturesSettings);
    await user.click(screen.getByRole("button", { name: "TableSig" }));
    const dialog = await screen.findByRole("dialog", { name: "Edit signature", hidden: true });
    const htmlBox = within(dialog).getByRole("textbox", { name: "HTML", hidden: true }) as HTMLTextAreaElement;

    await user.click(within(dialog).getByRole("button", { name: "Insert image from file", hidden: true }));
    const alert = await within(dialog).findByRole("alert");
    expect(alert.textContent).toContain("does not fit in the space left");
    expect(htmlBox.value).toBe(tableHtml);
    expect(save).not.toHaveBeenCalled();
  });

  it("replaces a failed remote Dropbox URL via Replace from file, clears it from the failed list, and autosaves", async () => {
    const dropboxRaw = "https://www.dropbox.com/scl/fi/abc/logo.png?rlkey=abc&amp;dl=1";
    const dropboxDecoded = "https://www.dropbox.com/scl/fi/abc/logo.png?rlkey=abc&dl=1";
    const tableHtml = `<table style="color:red"><tbody><tr><td><img src="${dropboxRaw}" alt="Logo"></td></tr></tbody></table>`;
    mail.prefs.signatures = [{ id: "s1", name: "DropboxSig", html: tableHtml }];
    vi.spyOn(api, "pickSignatureImage").mockResolvedValue(IMAGE);
    const save = vi.spyOn(api, "saveSignature")
      .mockResolvedValueOnce({
        id: "s1",
        name: "DropboxSig!",
        html: tableHtml,
        imageFailures: [{ url: dropboxDecoded, kind: "unreadable" }],
        replacements: [],
      })
      .mockImplementation(async (s) => ({ ...s }) as SavedSignature);

    const user = userEvent.setup();
    render(SignaturesSettings);
    await user.click(screen.getByRole("button", { name: "DropboxSig" }));
    const dialog = await screen.findByRole("dialog", { name: "Edit signature", hidden: true });

    // Trigger a save so the remote Dropbox image fails to embed.
    await user.type(within(dialog).getByRole("textbox", { name: "Name", hidden: true }), "!");
    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(1), { timeout: 4000 });

    const replaceBtn = await within(dialog).findByRole("button", { name: "Replace from file", hidden: true });
    await user.click(replaceBtn);

    const htmlBox = within(dialog).getByRole("textbox", { name: "HTML", hidden: true }) as HTMLTextAreaElement;
    await vi.waitFor(() => expect(htmlBox.value).toContain(`src="${IMAGE.src}"`));
    expect(htmlBox.value).not.toContain("dropbox.com");
    expect(htmlBox.value).toContain('style="color:red"');
    expect(within(dialog).queryByRole("button", { name: "Replace from file", hidden: true })).toBeNull();

    await vi.waitFor(() => expect(save).toHaveBeenCalledTimes(2), { timeout: 4000 });
    expect(save.mock.calls[1][0].html).toBe(htmlBox.value);
    expect(save.mock.calls[1][1]).toEqual([]);
  });
});
