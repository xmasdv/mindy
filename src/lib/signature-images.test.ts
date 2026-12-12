import { describe, expect, it, vi } from "vitest";
import { mail } from "./store.svelte";
import { api } from "./api";
import { mockInvoke } from "./mock";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

describe("signature images", () => {
  it("the native picker returns an optimized data: image with its size", async () => {
    const image = await api.pickSignatureImage();
    expect(image).toMatchObject({ width: 120, height: 40, name: "logo.png" });
    expect(image?.src.startsWith("data:image/png;base64,")).toBe(true);
    expect(await mockInvoke("pick_signature_image", {})).toEqual(image);
  });

  it("optimize action returns the summary and refreshes the saved signatures", async () => {
    mail.prefs.signatures = [];
    await mail.loadSignatures();
    const list = vi.spyOn(api, "listSignatures");
    const summary = await mail.optimizeSignatures();
    expect(summary).toEqual({ updated: 0, embedded: 0, optimized: 0, failed: [] });
    expect(list).toHaveBeenCalledTimes(1);
    expect(mail.prefs.signatures.length).toBeGreaterThan(0);
    list.mockRestore();
  });

});
