import { afterEach, describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: native.invoke }));

afterEach(() => { vi.unstubAllGlobals(); vi.resetModules(); native.invoke.mockReset(); });

describe("locale preference", () => {
  it("defaults to Latin American Spanish without browser globals", async () => {
    vi.stubGlobal("localStorage", undefined);
    vi.stubGlobal("document", undefined);
    const locale = await import("./locale.svelte");
    expect(locale.currentLocale()).toBe("es-419");
    expect(locale.tr("Hello", "Hola")).toBe("Hola");
    expect(() => locale.setLocale("en")).not.toThrow();
    expect(locale.tr("Hello", "Hola")).toBe("Hello");
  });

  it("loads, switches, persists and applies the language", async () => {
    const values = new Map<string, string>([["mindy.ui.locale", "en"]]);
    vi.stubGlobal("localStorage", { getItem: (key: string) => values.get(key) ?? null, setItem: (key: string, value: string) => values.set(key, value) });
    const document = { documentElement: { lang: "" } };
    vi.stubGlobal("document", document);
    const locale = await import("./locale.svelte");
    expect(locale.currentLocale()).toBe("en");
    expect(document.documentElement.lang).toBe("en");
    locale.setLocale("es-419");
    expect(locale.tr("Hello", "Hola")).toBe("Hola");
    expect(values.get("mindy.ui.locale")).toBe("es-419");
    expect(document.documentElement.lang).toBe("es-419");
    vi.resetModules();
    expect((await import("./locale.svelte")).currentLocale()).toBe("es-419");
  });

  it("does not let a late native read replace a newer selection", async () => {
    let resolve!: (value: string) => void;
    native.invoke.mockImplementation((command: string) => command === "read_language" ? new Promise<string>(r => { resolve = r; }) : Promise.resolve());
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
    const document = { documentElement: { lang: "" } };
    vi.stubGlobal("document", document);
    const locale = await import("./locale.svelte");
    locale.setLocale("en");
    resolve("es-419");
    await Promise.resolve();
    await Promise.resolve();
    expect(locale.currentLocale()).toBe("en");
    expect(document.documentElement.lang).toBe("en");
    expect(native.invoke).toHaveBeenCalledWith("set_language", { locale: "en" });
  });

  it("falls back for invalid values and unavailable storage", async () => {
    vi.stubGlobal("localStorage", { getItem: () => "fr", setItem: () => { throw new Error("denied"); } });
    const locale = await import("./locale.svelte");
    expect(locale.currentLocale()).toBe("es-419");
    expect(() => locale.setLocale("en")).not.toThrow();
    expect(locale.currentLocale()).toBe("en");
  });
});
