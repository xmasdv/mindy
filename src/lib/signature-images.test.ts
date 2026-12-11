import { describe, expect, it, vi } from "vitest";
import { mail } from "./store.svelte";
import { api } from "./api";
import { mockInvoke } from "./mock";
import settings from "./components/SignaturesSettings.svelte?raw";
import editor from "./components/RichTextEditor.svelte?raw";

vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));

describe("signature images", () => {
  it("the native picker returns an optimized data: image with its size", async () => {
    const image = await api.pickSignatureImage();
    expect(image).toMatchObject({ width: 120, height: 40, name: "logo.png" });
    expect(image?.src.startsWith("data:image/png;base64,")).toBe(true);
    expect(await mockInvoke("pick_signature_image", {})).toEqual(image);
  });

  it("the signature editor uses the native picker and the generic editor still falls back to the file input", () => {
    expect(settings).toContain("pickImage={api.pickSignatureImage}");
    expect(editor).toContain("pickImage: pickLocalImage");
    expect(editor).toMatch(/if \(!pickLocalImage\) \{\s*imageInput\.click\(\);/);
    expect(editor).toContain("setImage({ src: image.src");
    expect(editor).toContain('type="file" accept="image/*"');
  });

  it("optimize action returns the summary and refreshes the saved signatures", async () => {
    mail.signatures = [];
    await mail.loadSignatures();
    const list = vi.spyOn(api, "listSignatures");
    const summary = await mail.optimizeSignatures();
    expect(summary).toEqual({ updated: 0, embedded: 0, optimized: 0, failed: [] });
    expect(list).toHaveBeenCalledTimes(1);
    expect(mail.signatures.length).toBeGreaterThan(0);
    list.mockRestore();
  });

  it("the settings section shows the optimize button and the summary", () => {
    expect(settings).toContain('"Optimize signatures"');
    expect(settings).toContain("mail.optimizeSignatures()");
    expect(settings).toContain("images embedded");
    expect(settings).toContain("failed.length");
  });
});
