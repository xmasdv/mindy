import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { takeHandoff } from "./compose-handoff";
import { emptyDraft } from "./format";
import { startPendingSend, type PendingSendInput } from "./pending-send";
import { mail } from "./store.svelte";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_MS } from "./undo-send";
import type { DraftRef } from "./types";
import { resetStore } from "./test-support";

vi.mock("#lib/locale.svelte", () => ({ tr: (_en: string, es: string) => es, currentLocale: () => "es-419" }));

const draftRef = (uid: number): DraftRef => ({ accountId: "a", folder: "Drafts", uidValidity: 1, uid });
const input = (extra: Partial<PendingSendInput> = {}): PendingSendInput => ({
  draft: { ...emptyDraft("a"), mode: "reply", to: "x@y.z", subject: "Re: Plan" },
  recipients: { to: ["x@y.z"], cc: [], bcc: [] },
  content: { html: "<p>ok</p>", text: "ok", attachments: [], forward: null },
  identityId: null,
  saved: null,
  restore: { files: [], forwarded: [], signatureId: "", signatureTouched: false, showCcBcc: false },
  ...extra,
});

let send: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  vi.useFakeTimers();
  vi.restoreAllMocks();
  resetStore(mail);
  mail.unsent = [];
  takeHandoff();
  toasts.items.splice(0);
  send = vi.spyOn(mail, "send").mockResolvedValue(undefined);
});
afterEach(() => vi.useRealTimers());

describe("un envío en su ventana para deshacer", () => {
  it("sale aunque el redactor ya no esté, y el aviso con Deshacer dura toda la ventana", async () => {
    const pending = startPendingSend(input());
    pending.detach();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS - 1500);
    expect(toasts.items.some((t) => t.action?.label === "Deshacer")).toBe(true);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1500);
    expect(send).toHaveBeenCalledTimes(1);
    expect(await pending.result).toBe("sent");
  });

  it("si falla sin redactor, avisa y vuelve a abrir el mensaje", async () => {
    send.mockRejectedValue(new Error("boom"));
    const pending = startPendingSend(input());
    pending.detach();
    await vi.advanceTimersByTimeAsync(UNDO_SEND_MS);
    await expect(pending.result).rejects.toThrow("boom");
    await vi.advanceTimersByTimeAsync(0);
    expect(toasts.items.some((t) => t.kind === "error" && t.message.includes("No se pudo enviar el mensaje") && t.message.includes("Se abrió de nuevo"))).toBe(true);
    expect(mail.compose).toMatchObject({ subject: "Re: Plan" });
  });

  it("con otro redactor abierto avisa que el mensaje se abrirá al cerrarlo", async () => {
    mail.compose = { ...emptyDraft("a"), subject: "Otro" };
    const pending = startPendingSend(input());
    pending.detach();
    pending.cancel();
    await pending.result;
    await vi.advanceTimersByTimeAsync(0);
    expect(toasts.items.some((t) => t.message === "Un mensaje que no se envió se abrirá cuando cierres este.")).toBe(true);
    mail.closeCompose();
    expect(mail.compose?.subject).toBe("Re: Plan");
  });

  it("un borrador con envío pendiente no se abre: 'Este mensaje se está enviando.'", async () => {
    const getDraft = vi.spyOn(api, "getDraft").mockRejectedValue(new Error("no debe llamarse"));
    const pending = startPendingSend(input({ saved: draftRef(4) }));
    await mail.resumeDraft(draftRef(4));
    expect(getDraft).not.toHaveBeenCalled();
    expect(toasts.items.some((t) => t.message === "Este mensaje se está enviando.")).toBe(true);
    pending.cancel();
  });
});
