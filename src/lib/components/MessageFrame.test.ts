// @vitest-environment happy-dom
import { describe, expect, it, beforeEach, afterEach, vi } from "vitest";
import { render, fireEvent, screen, waitFor } from "@testing-library/svelte";
import MessageFrame from "./MessageFrame.svelte";
import AppearanceSettings from "./AppearanceSettings.svelte";
import { api } from "#lib/api";
import { setLocale } from "#lib/locale.svelte";
import { t } from "#lib/i18n";
import { toasts } from "#lib/toast.svelte";
import { theme } from "#lib/theme.svelte";
import { DARK_MESSAGES_KEY } from "#lib/themes";
import { buildMailCorpus } from "#lib/dark-mail.fixtures";

describe("MessageFrame dark-mode rendering", () => {
  beforeEach(() => {
    localStorage.clear();
    theme.set("light");
    theme.setDarkMessages(true);
  });

  it("keeps light and Brisa themes byte-identical to light rendering across the entire 14-case corpus", () => {
    const corpus = buildMailCorpus();
    for (const fixture of corpus) {
      theme.set("light");
      const light = render(MessageFrame, { props: { html: fixture.html, title: fixture.name } });
      const lightDoc = light.container.querySelector("iframe")!.getAttribute("srcdoc")!;
      light.unmount();

      theme.set("brisa");
      const brisa = render(MessageFrame, { props: { html: fixture.html, title: fixture.name } });
      const brisaDoc = brisa.container.querySelector("iframe")!.getAttribute("srcdoc")!;
      brisa.unmount();

      theme.set("dark");
      const original = render(MessageFrame, {
        props: { html: fixture.html, title: fixture.name, originalColours: true },
      });
      const originalDoc = original.container.querySelector("iframe")!.getAttribute("srcdoc")!;
      original.unmount();

      expect(lightDoc).toContain('<meta name="color-scheme" content="light">');
      if (fixture.nativeDark) {
        expect(lightDoc).not.toContain("prefers-color-scheme: dark");
        expect(lightDoc).toContain("background-color: #ffffff");
      } else {
        expect(lightDoc).toContain(`<body>${fixture.html}</body>`);
      }
      expect(brisaDoc).toBe(lightDoc);
      expect(originalDoc).toBe(lightDoc);
    }
  });

  it("switches to dark color-scheme and adapted HTML in dark theme without adding scripts or changing sandbox", () => {
    theme.set("dark");
    const html = '<div style="background-color:#ffffff;color:#111111">Hello dark reader</div>';
    const { container, unmount } = render(MessageFrame, { props: { html, title: "Dark test" } });
    const iframe = container.querySelector("iframe")!;
    const srcdoc = iframe.getAttribute("srcdoc")!;

    expect(iframe.getAttribute("sandbox")).toBe("allow-same-origin");
    expect(iframe.classList.contains("dark")).toBe(true);
    expect(srcdoc).toContain('<meta name="color-scheme" content="dark">');
    expect(srcdoc).toContain("color-scheme: dark;");
    expect(srcdoc).not.toContain("<script");
    expect(srcdoc).not.toContain("#ffffff");
    unmount();
  });

  it("honours the darkMessages preference when turned off", () => {
    theme.set("dark");
    theme.setDarkMessages(false);
    const html = '<p style="color:#111111">Stay light</p>';
    const { container, unmount } = render(MessageFrame, { props: { html, title: "Setting off" } });
    const iframe = container.querySelector("iframe")!;
    expect(iframe.classList.contains("dark")).toBe(false);
    expect(iframe.getAttribute("srcdoc")).toContain('<meta name="color-scheme" content="light">');
    expect(iframe.getAttribute("srcdoc")).toContain(`<body>${html}</body>`);
    unmount();
  });

  it("reacts to OS colour-scheme changes when theme preference is system", () => {
    theme.set("system");
    theme.onSystemChange(false);
    const html = '<p style="color:#111111">Follow system</p>';
    const { container, unmount } = render(MessageFrame, { props: { html, title: "System" } });
    const iframe = container.querySelector("iframe")!;
    expect(iframe.getAttribute("srcdoc")).toContain('<meta name="color-scheme" content="light">');

    theme.onSystemChange(true);
    expect(theme.resolved.scheme).toBe("dark");
    unmount();
  });
});

describe("AppearanceSettings dark messages switch", () => {
  beforeEach(() => {
    localStorage.clear();
    theme.set("dark");
    theme.setDarkMessages(true);
  });

  it("defaults to on and persists toggling the setting", async () => {
    const { getByRole, unmount } = render(AppearanceSettings);
    const toggle = getByRole("switch") as HTMLInputElement;
    expect(toggle.checked).toBe(true);

    await fireEvent.click(toggle);
    expect(theme.darkMessages).toBe(false);
    expect(localStorage.getItem(DARK_MESSAGES_KEY)).toBe("false");

    await fireEvent.click(toggle);
    expect(theme.darkMessages).toBe(true);
    expect(localStorage.getItem(DARK_MESSAGES_KEY)).toBe("true");
    unmount();
  });
});

const TINY_PNG =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

function attachIframeDoc(iframe: HTMLIFrameElement, bodyHtml: string): Document {
  const doc = document.implementation.createHTMLDocument("mail");
  doc.body.innerHTML = bodyHtml;
  Object.defineProperty(iframe, "contentDocument", { value: doc, configurable: true });
  vi.spyOn(iframe, "getBoundingClientRect").mockReturnValue({
    left: 100,
    top: 50,
    right: 600,
    bottom: 450,
    width: 500,
    height: 400,
    x: 100,
    y: 50,
    toJSON: () => ({}),
  });
  return doc;
}

function markImgLoaded(img: HTMLImageElement, width = 80, height = 60) {
  Object.defineProperty(img, "complete", { value: true, configurable: true });
  Object.defineProperty(img, "naturalWidth", { value: width, configurable: true });
  Object.defineProperty(img, "naturalHeight", { value: height, configurable: true });
}

describe("MessageFrame inline image context menu", () => {
  beforeEach(() => {
    localStorage.clear();
    setLocale("en");
    toasts.items.length = 0;
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("opens Copy image and Save image as… menu on right-clicking a loaded inline image (EN and ES)", async () => {
    const html = `<p><img src="${TINY_PNG}" alt="Receipt"></p>`;
    const { container, unmount } = render(MessageFrame, { props: { html, title: "Image test" } });
    const iframe = container.querySelector("iframe")!;
    const doc = attachIframeDoc(iframe, html);
    const img = doc.querySelector("img")!;
    markImgLoaded(img);
    await fireEvent.load(iframe);

    const ctx = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 20, clientY: 15 });
    img.dispatchEvent(ctx);
    expect(ctx.defaultPrevented).toBe(true);

    expect(await screen.findByRole("menu", { name: t("reader.image.menuLabel") })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: "Copy image" })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: "Save image as…" })).toBeTruthy();

    // Switch locale to Spanish (neutral Latin American "tú") and verify labels.
    setLocale("es-419");
    await waitFor(() => {
      expect(screen.getByRole("menuitem", { name: "Copiar imagen" })).toBeTruthy();
      expect(screen.getByRole("menuitem", { name: "Guardar imagen como…" })).toBeTruthy();
    });
    unmount();
  });

  it("suppresses native menu and opens image menu even when the image is wrapped inside a link", async () => {
    const html = `<a href="https://deceptive.example/login"><img src="${TINY_PNG}" alt="Banner"></a>`;
    const { container, unmount } = render(MessageFrame, { props: { html, title: "Linked image" } });
    const iframe = container.querySelector("iframe")!;
    const doc = attachIframeDoc(iframe, html);
    const img = doc.querySelector("img")!;
    markImgLoaded(img);
    await fireEvent.load(iframe);

    const ctx = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 });
    img.dispatchEvent(ctx);
    expect(ctx.defaultPrevented).toBe(true);
    expect(await screen.findByRole("menuitem", { name: t("reader.image.copy") })).toBeTruthy();
    unmount();
  });

  it("copies an inline PNG image to clipboard locally and shows a success toast", async () => {
    const write = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal(
      "ClipboardItem",
      class {
        items: Record<string, Blob>;
        constructor(items: Record<string, Blob>) {
          this.items = items;
        }
      },
    );
    Object.defineProperty(navigator, "clipboard", { value: { write }, configurable: true });
    const fetchSpy = vi.spyOn(globalThis, "fetch");

    const html = `<p><img src="${TINY_PNG}" alt="Logo"></p>`;
    const { container, unmount } = render(MessageFrame, { props: { html, title: "Copy test" } });
    const iframe = container.querySelector("iframe")!;
    const doc = attachIframeDoc(iframe, html);
    const img = doc.querySelector("img")!;
    markImgLoaded(img);
    await fireEvent.load(iframe);

    img.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 12, clientY: 12 }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: t("reader.image.copy") }));

    await waitFor(() => {
      expect(write).toHaveBeenCalledTimes(1);
      expect(toasts.items.some((item) => item.kind === "success" && item.message === t("reader.image.copied"))).toBe(true);
    });
    expect(fetchSpy).not.toHaveBeenCalled();
    unmount();
  });

  it("saves an inline image through api.saveInlineImage and stays silent on cancel", async () => {
    const saveSpy = vi
      .spyOn(api, "saveInlineImage")
      .mockResolvedValueOnce("/tmp/Receipt.png")
      .mockResolvedValueOnce(null);

    const html = `<p><img src="${TINY_PNG}" alt="Receipt"></p>`;
    const { container, unmount } = render(MessageFrame, { props: { html, title: "Save test" } });
    const iframe = container.querySelector("iframe")!;
    const doc = attachIframeDoc(iframe, html);
    const img = doc.querySelector("img")!;
    markImgLoaded(img);
    await fireEvent.load(iframe);

    // Save confirmed -> success toast.
    img.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 12, clientY: 12 }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: t("reader.image.save") }));

    await waitFor(() => {
      expect(saveSpy).toHaveBeenCalledTimes(1);
      expect(saveSpy.mock.calls[0][1]).toBe("Receipt.png");
      expect(saveSpy.mock.calls[0][0].slice(0, 4)).toEqual([0x89, 0x50, 0x4e, 0x47]);
      expect(
        toasts.items.some((item) => item.kind === "success" && item.message === t("reader.image.saved", { path: "/tmp/Receipt.png" })),
      ).toBe(true);
    });

    // Save cancelled -> no new toast.
    toasts.items.length = 0;
    img.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 12, clientY: 12 }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: t("reader.image.save") }));
    await waitFor(() => expect(saveSpy).toHaveBeenCalledTimes(2));
    expect(toasts.items).toHaveLength(0);
    unmount();
  });

  it("does not open the image menu for broken images or plain text, and preserves selected-text native menu", async () => {
    const html = `<p id="txt">Hello world</p><img src="" alt="blocked">`;
    const { container, unmount } = render(MessageFrame, { props: { html, title: "Fallback test" } });
    const iframe = container.querySelector("iframe")!;
    const doc = attachIframeDoc(iframe, html);
    await fireEvent.load(iframe);

    const broken = doc.querySelector("img")!;
    const brokenCtx = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    broken.dispatchEvent(brokenCtx);
    expect(brokenCtx.defaultPrevented).toBe(true);
    expect(screen.queryByRole("menu")).toBeNull();

    // Selected text keeps native menu (not prevented).
    vi.spyOn(doc, "getSelection").mockReturnValue({ toString: () => "Hello" } as Selection);
    const p = doc.getElementById("txt")!;
    const textCtx = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    p.dispatchEvent(textCtx);
    expect(textCtx.defaultPrevented).toBe(false);
    expect(screen.queryByRole("menu")).toBeNull();
    unmount();
  });
});
