// @vitest-environment happy-dom
import { cleanup, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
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
});
