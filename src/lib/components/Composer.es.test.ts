// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "#lib/api";
import { emptyDraft } from "#lib/format";
import { mail } from "#lib/store.svelte";
import { resetStore } from "#lib/test-support";
import type { Account } from "#lib/types";
import ComposerTestHost from "./ComposerTestHost.svelte";

vi.mock("#lib/locale.svelte", () => ({ tr: (_en: string, es: string) => es, currentLocale: () => "es-419" }));

const ref = (uid: number) => ({ accountId: "a", folder: "Drafts", uidValidity: 1, uid });

beforeEach(() => {
  vi.restoreAllMocks();
  resetStore(mail);
  mail.accounts.items = [{ id: "a", email: "ada@example.com", username: "ada@example.com", displayName: "Ada" } as Account];
  mail.prefs.signatures = [];
  vi.spyOn(mail, "ensureSignatures").mockResolvedValue(undefined as never);
  vi.spyOn(api, "listIdentities").mockResolvedValue([]);
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("redactor", () => {
  it("una lectura fallida de los adjuntos tras guardar cancela el envío con un aviso en español", async () => {
    const send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
    vi.spyOn(api, "saveDraft").mockResolvedValue({ draft: ref(7), previousRemoved: true });
    vi.spyOn(api, "getDraft").mockRejectedValue(new Error("IMAP down"));
    vi.spyOn(mail, "withRole").mockImplementation((_id, run) => run() as never);
    render(ComposerTestHost, { draft: {
      ...emptyDraft("a"), to: "x@y.z", subject: "Hola",
      forward: { ref: ref(4), attachments: [{ index: 0, filename: "a.pdf", size: 10 }] },
      resume: { draft: ref(4), html: "<p>hi</p>", identityId: null, remoteImages: "none" },
    } });
    const dialog = await screen.findByRole("main", { hidden: true });
    const sendButton = await vi.waitFor(() => {
      const b = within(dialog).getByRole("button", { name: "Enviar", hidden: true }) as HTMLButtonElement;
      if (b.disabled) throw new Error("not ready");
      return b;
    }, { timeout: 3000 });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    await fireEvent.input(within(dialog).getByLabelText("Asunto"), { target: { value: "Hola otra vez" } });
    await vi.advanceTimersByTimeAsync(4100);
    sendButton.click();
    await vi.advanceTimersByTimeAsync(6000);
    expect(within(dialog).getByRole("alert", { hidden: true }).textContent).toContain("No se pudieron leer los adjuntos del borrador guardado. El mensaje no se envió.");
    expect(send).not.toHaveBeenCalled();
  });
});
