import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import * as composeWindows from "./compose-windows";
import { takeHandoff } from "./compose-handoff";
import { emptyDraft } from "./format";
import { startPendingSend, type PendingSendInput } from "./pending-send";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_MS } from "./undo-send";
import type { DraftRef } from "./types";
import { detailOf, resetStore } from "./test-support";

vi.mock("#lib/locale.svelte", () => ({ tr: (_en: string, es: string) => es, currentLocale: () => "es-419" }));

const draftRef = (uid: number): DraftRef => ({ accountId: "a", folder: "Drafts", uidValidity: 1, uid });
const input = (extra: Partial<PendingSendInput> = {}): PendingSendInput => ({
  draft: { ...emptyDraft("a"), mode: "reply", to: "x@y.z", subject: "Re: Plan" },
  recipients: { to: ["x@y.z"], cc: [], bcc: [] },
  body: { html: "<p>ok</p>", text: "ok" },
  identityId: null,
  saved: null,
  source: Promise.resolve({ saved: extra.saved ?? null, forward: null, files: [], forwarded: [], stale: false }),
  restore: { signatureId: "", signatureTouched: false, showCcBcc: false },
  ...extra,
});

const begin = (...args: Parameters<typeof startPendingSend>) => startPendingSend(...args)!;

let send: ReturnType<typeof vi.spyOn>;
let openWindowHandoff: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  vi.useFakeTimers();
  vi.restoreAllMocks();
  resetStore(mail);
  mail.composer.reset();
  takeHandoff();
  toasts.items.splice(0);
  send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
  openWindowHandoff = vi.spyOn(composeWindows, "openComposeWithHandoff").mockResolvedValue("compose-1");
});
afterEach(() => vi.useRealTimers());

describe("un envío en su ventana para deshacer", () => {
  it("sale aunque el redactor ya no esté, y el aviso con Deshacer dura toda la ventana", async () => {
    const pending = begin(input());
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS - 1500);
    expect(toasts.items.some((t) => t.action?.label === "Deshacer")).toBe(true);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(await pending.result).toBe("sent");
  });

  it("si falla sin redactor, avisa y vuelve a abrir el mensaje", async () => {
    send.mockRejectedValue(new Error("boom"));
    const pending = begin(input());
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(pending.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(toasts.items.some((t) => t.kind === "error" && t.message.includes("No se pudo enviar el mensaje") && t.message.includes("Se abrió de nuevo"))).toBe(true);
    expect(openWindowHandoff).toHaveBeenCalledWith(expect.objectContaining({ draft: expect.objectContaining({ subject: "Re: Plan" }) }));
  });

  it("con otro redactor en línea abierto avisa que el mensaje se abrirá al cerrarlo", async () => {
    const source = { accountId: "a", folder: "INBOX", uidValidity: 1, uid: 3 };
    mail.reader.openKey = JSON.stringify(["a", "INBOX", 1, 3]);
    mail.reader.openRef = source;
    mail.reader.detail = detailOf(source, { subject: "Plan" });
    mail.composer.openInline({ ...emptyDraft("a"), subject: "Otro" });
    const pending = begin(input({ inline: true }));
    pending.cancel();
    await pending.result;
    await vi.advanceTimersByTimeAsync(0);
    expect(toasts.items.some((t) => t.message === "Un mensaje que no se envió se abrirá cuando cierres este.")).toBe(true);
    mail.closeCompose();
    expect(mail.composer.draft?.subject).toBe("Re: Plan");
  });

  it("un borrador con envío pendiente no se abre: 'Este mensaje se está enviando.'", async () => {
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-2");
    const pending = begin(input({ saved: draftRef(4) }));
    await mail.resumeDraft(draftRef(4));
    expect(openWindow).not.toHaveBeenCalled();
    expect(toasts.items.some((t) => t.message === "Este mensaje se está enviando.")).toBe(true);
    pending.cancel();
  });

  it("un fallo con entrega incierta reabre el mensaje con la advertencia y el aviso en español", async () => {
    send.mockRejectedValue(new Error("boom"));
    const pending = begin(input());
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(pending.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(openWindowHandoff).toHaveBeenCalledWith(expect.objectContaining({ handoff: expect.objectContaining({ uncertain: true }) }));
    expect(toasts.items.some((t) => t.message.includes("Se abrió de nuevo"))).toBe(true);
  });

  it("un envío pendiente rechazado libera el reclamo y luego permite abrir el borrador", async () => {
    const openWindow = vi.spyOn(api, "openComposeWindow").mockResolvedValue("compose-2");
    const pending = begin(input({ saved: draftRef(21) }));
    await mail.resumeDraft(draftRef(21));
    expect(openWindow).not.toHaveBeenCalled();
    expect(toasts.items.some((t) => t.message === "Este mensaje se está enviando.")).toBe(true);
    pending.cancel();
    await pending.result;
    await vi.advanceTimersByTimeAsync(0);
    await mail.resumeDraft(draftRef(21));
    expect(openWindow).toHaveBeenCalledTimes(1);
  });
});
